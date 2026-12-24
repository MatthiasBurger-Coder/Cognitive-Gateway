//! Only observed test results enter the existing CG-18 and CG-22 stores.
use gateway_application::{
    experience_patterns::{PatternLimits, VerifiedExecution, inspect_patterns},
    memory::{MemoryAction, MemoryApplication, MemoryChange},
};
use gateway_daemon::{
    declarative_cli::memory_database_config,
    postgres_experience::{PostgresExperienceStore, RetentionPolicy},
    postgres_memory::PostgresMemoryStore,
};
use gateway_domain::{
    Confidence, ContentDigest, ContextScopeId, EvidenceId, FactId, FreshnessStatus, NonEmptyText,
    ProvenanceId, QualityMetadata, ReferenceId, SensitivityClass, TrustClass, Uncertainty,
    UnixTimestamp,
    learning::FingerprintSignal,
    memory::{ExperienceRecord, MEMORY_SCHEMA_VERSION, MemoryPayload},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Outcome, Result, Target, valid_case};

pub struct History {
    memory: MemoryApplication<PostgresMemoryStore>,
    source: PostgresExperienceStore,
    scope: ContextScopeId,
}

#[derive(Default, Serialize)]
pub struct Advice {
    pub successes: usize,
    pub failures: usize,
    pub regression: Option<String>,
    pub source: Option<ReferenceId>,
}

fn now() -> Result<UnixTimestamp> {
    Ok(UnixTimestamp::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock")?
            .as_secs() as i64,
    ))
}

impl History {
    pub fn connect(scope: ContextScopeId) -> Result<Self> {
        let mut config = memory_database_config()?;
        config.connect_timeout(std::time::Duration::from_secs(2));
        let memory =
            PostgresMemoryStore::connect_config(&config).map_err(|_| "memory unavailable")?;
        let source = PostgresExperienceStore::connect_config(&config, RetentionPolicy::default())
            .map_err(|_| "experience unavailable")?;
        Ok(Self {
            memory: MemoryApplication::new(memory),
            source,
            scope,
        })
    }

    fn patterns(&self) -> Result<gateway_application::experience_patterns::PatternReport> {
        inspect_patterns(
            &self.memory,
            &self.source,
            &self.scope,
            now()?,
            PatternLimits::default(),
        )
        .map_err(|_| "experience lookup failed")
    }

    pub fn related(&self, digest: &str) -> Result<Vec<serde_json::Value>> {
        let mut related = Vec::new();
        let executed = format!("executed-{digest}");
        let context = format!("context-{digest}");
        for group in self.patterns()?.findings {
            let [FingerprintSignal::Fact(fact)] = group.fingerprint.signals() else {
                continue;
            };
            let fields: Vec<_> = fact.as_str().split('.').collect();
            let [kind, package, suite] = fields.as_slice() else {
                continue;
            };
            let package = match (*kind, group.runtime.as_str()) {
                ("python", "python-unittest-v1") => format!("python:{package}"),
                ("cargo", "cargo-integration-v1") => package.to_string(),
                _ => continue,
            };
            let latest = group
                .failures
                .iter()
                .chain(&group.successes)
                .max_by_key(|item| item.observed_at);
            let Some(latest) = latest else { continue };
            if !latest
                .evidence
                .iter()
                .any(|e| e.as_str() == executed || e.as_str() == context)
            {
                continue;
            }
            let pin = latest.basis.memory();
            if Target::new(&package, suite).is_err()
                || !self
                    .memory
                    .revalidate_reference(pin, now()?)
                    .map_err(|_| "revalidation failed")?
            {
                continue;
            }
            let relation = if latest.evidence.iter().any(|e| e.as_str() == executed) {
                "executed"
            } else {
                "declared"
            };
            related.push(
                serde_json::json!({"target":[package,suite],"relation":relation,"source":pin.id}),
            );
            if related.len() >= 16 {
                break;
            }
        }
        Ok(related)
    }

    pub fn advice(&self, target: &Target) -> Result<Advice> {
        let report = self.patterns()?;
        let signal =
            FingerprintSignal::Fact(FactId::new(target.key()).map_err(|_| "invalid suite")?);
        let mut advice = Advice::default();
        for group in report.findings {
            if group.runtime.as_str() != target.runtime()
                || group.fingerprint.signals() != std::slice::from_ref(&signal)
            {
                continue;
            }
            advice.successes = group.observed_success_count;
            advice.failures = group.observed_failure_count;
            if let Some(failure) = group
                .failures
                .iter()
                .filter(|x| x.semantic_hint.as_deref().is_some_and(valid_case))
                .max_by_key(|x| x.observed_at)
            {
                let pin = failure.basis.memory();
                if self
                    .memory
                    .revalidate_reference(pin, now()?)
                    .map_err(|_| "revalidation failed")?
                {
                    advice.regression = failure.semantic_hint.clone();
                    advice.source = Some(pin.id.clone());
                }
            }
        }
        Ok(advice)
    }

    pub fn record(
        &mut self,
        target: &Target,
        result: &Outcome,
        context: Option<String>,
    ) -> Result<ReferenceId> {
        let signal =
            FingerprintSignal::Fact(FactId::new(target.key()).map_err(|_| "invalid suite")?);
        let runtime = target.runtime();
        let python = runtime == "python-unittest-v1";
        let prefix = if python { "python" } else { "cargo" };
        let at = now()?;
        let instant = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock")?
            .as_nanos();
        let receipt =
            serde_json::to_vec(&(runtime, &self.scope, &signal, instant, result, &context))
                .map_err(|_| "receipt encoding")?;
        let digest = format!("{:x}", Sha256::digest(receipt));
        let reference = |s: &str| ReferenceId::new(s).map_err(|_| "reference");
        let trace = reference(&format!("{prefix}-trace-{digest}"))?;
        let id = reference(&format!("{prefix}-result-{digest}"))?;
        let validation = reference(if python {
            "unittest-exit-and-summary-v1"
        } else {
            "libtest-exit-and-summary-v1"
        })?;
        let label = reference(if result.passed {
            "suite-passed"
        } else {
            "suite-failed"
        })?;
        let age = RetentionPolicy::default().max_age_seconds;
        let record = ExperienceRecord {
            schema_version: MEMORY_SCHEMA_VERSION,
            id: id.clone(),
            scope: self.scope.clone(),
            provenance: ProvenanceId::new(runtime).map_err(|_| "provenance")?,
            source_snapshot: trace.clone(),
            source_digest: ContentDigest::new(digest).map_err(|_| "digest")?,
            source_version: NonEmptyText::new(instant.to_string()).map_err(|_| "timestamp")?,
            created_at: at,
            observed_at: at,
            valid_from: at,
            expires_at: UnixTimestamp::new(at.seconds() + age),
            max_age_seconds: age as u64,
            quality: QualityMetadata::new(
                TrustClass::DerivedAssessment,
                SensitivityClass::Normal,
                Confidence::score(1.0).map_err(|_| "confidence")?,
                FreshnessStatus::Fresh,
                Uncertainty::None,
            ),
            validation: Some(validation.clone()),
            label_basis: Some(label.clone()),
            outcome: Some(
                NonEmptyText::new(if result.passed { "SUCCESS" } else { "FAILURE" })
                    .map_err(|_| "outcome")?,
            ),
            payload: Some(MemoryPayload::Reference(trace.clone())),
        };
        let mut execution = VerifiedExecution {
            memory_id: id.clone(),
            runtime: reference(runtime)?,
            trace,
            evaluation: reference("full-suite")?,
            validation,
            evidence: vec![
                EvidenceId::new(label.as_str()).map_err(|_| "evidence")?,
                EvidenceId::new(format!("tests-{}", result.tests)).map_err(|_| "count")?,
                EvidenceId::new(format!("failed-{}", result.failed)).map_err(|_| "count")?,
                EvidenceId::new(format!("stdout-{}", result.output_digest))
                    .map_err(|_| "output digest")?,
            ],
            label_basis: label,
            signals: vec![signal],
            semantic_hint: result.first_failure.clone(),
        };
        for file in &result.files {
            execution
                .evidence
                .push(EvidenceId::new(format!("executed-{file}")).map_err(|_| "file")?);
        }
        if let Some(file) = context {
            execution
                .evidence
                .push(EvidenceId::new(format!("context-{file}")).map_err(|_| "context")?);
        }
        let entry = self
            .memory
            .admit(record, reference(&format!("{prefix}-observation"))?, at)
            .map_err(|_| "memory admission failed")?;
        self.memory
            .curate(
                &self.scope,
                &id,
                entry.revision,
                MemoryChange {
                    action: MemoryAction::Validate,
                    reason: reference(&format!("{prefix}-verification"))?,
                    at,
                    replacement: None,
                    successor: None,
                },
            )
            .map_err(|_| "memory validation failed")?;
        self.source
            .record_verified(&self.memory, &self.scope, at, execution)
            .map_err(|_| "experience indexing failed")?;
        Ok(id)
    }
}
