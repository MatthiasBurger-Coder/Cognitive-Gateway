//! Verified session handoff to EPIC-03 governed memory.
use super::{LocalSessionHost, PostgresSessionStore};
use crate::local_sessions::invalid_input;
use crate::{
    postgres_experience::{PostgresExperienceError, PostgresExperienceStore, RetentionPolicy},
    postgres_memory::PostgresMemoryStore,
};
use gateway_application::{
    experience_patterns::VerifiedExecution,
    memory::{MemoryAction, MemoryApplication, MemoryChange, MemoryError, MemoryStore},
    sessions::{
        ArtifactStoragePort, DispatchKnowledge, OwnerBinding, PrincipalId, RecordKind,
        SessionError, SessionId, SessionJournalPort, SessionRepositoryPort, SessionState,
        StructuredSessionHost, content_reference,
    },
};
use gateway_domain::{
    Confidence, ContentDigest, EvidenceId, FactId, FreshnessStatus, NonEmptyText, ProvenanceId,
    QualityMetadata, ReferenceId, SensitivityClass, TrustClass, Uncertainty, UnixTimestamp,
    learning::FingerprintSignal,
    memory::{CurationState, ExperienceRecord, MEMORY_SCHEMA_VERSION, MemoryEntry, MemoryPayload},
};
use serde_json::{Value, json};

pub(super) fn record(
    host: &LocalSessionHost,
    repository: &PostgresSessionStore,
    owner: &OwnerBinding,
    session: &SessionId,
    issuer: &PrincipalId,
    curate: bool,
) -> Result<Value, SessionError> {
    let checkpoint = repository.load(owner, session)?.checkpoint;
    if checkpoint.snapshot.state != SessionState::Completed
        || checkpoint.snapshot.dispatch_knowledge != DispatchKnowledge::Verified
    {
        return Err(SessionError::InvalidState);
    }
    let after = checkpoint
        .effect_claim
        .as_ref()
        .and_then(|effect| effect.after.as_ref())
        .ok_or(SessionError::UnsupportedCapability)?;
    let evidence = checkpoint
        .snapshot
        .final_evidence
        .as_ref()
        .ok_or(SessionError::Unavailable)?;
    if repository.record_kind(owner, evidence)? != RecordKind::Evidence {
        return Err(SessionError::InvalidInput);
    }
    let bytes = repository.load_artifact(owner, evidence)?;
    if content_reference(evidence.id().as_str(), &bytes)? != *evidence {
        return Err(SessionError::InvalidInput);
    }
    let receipt: Value = serde_json::from_slice(&bytes).map_err(invalid_input)?;
    let scope = checkpoint.goal.scope();
    if receipt["contract"] != "cg.connector-post-effect-goal-verification"
        || receipt["contract_version"] != "1.0"
        || receipt["owner"] != json!(owner)
        || receipt["scope"] != json!(scope)
        || receipt["session"] != json!(session)
        || receipt["run"] != json!(checkpoint.snapshot.run)
        || receipt["after"] != json!(after.record)
    {
        return Err(SessionError::InvalidInput);
    }
    let label = receipt["evidence"]
        .as_array()
        .and_then(|labels| labels.first())
        .and_then(Value::as_str)
        .ok_or(SessionError::InvalidInput)?;
    let validation = receipt["validation"]
        .as_str()
        .ok_or(SessionError::InvalidInput)?;
    host.issuer(owner, issuer)?;
    let current = host.current()?;
    let retention = current
        .sessions
        .as_ref()
        .and_then(|config| config.experience_retention_seconds)
        .filter(|seconds| *seconds > 0)
        .ok_or(SessionError::UnsupportedCapability)?;
    host.access.selected_repository(&current)?;

    let now = seconds(host.now_ms()?)?;
    let observed = seconds(after.verified_at_ms)?;
    let store = PostgresMemoryStore::from_pool(repository.database())
        .map_err(|_| SessionError::StorageUnavailable)?;
    let mut memory = MemoryApplication::new(store);
    let (mut entry, inserted) = VerifiedOutcome {
        scope,
        run: &checkpoint.snapshot.run,
        evidence,
        validation,
        label,
        observed,
        retention,
    }
    .record(&mut memory, now, curate)?;
    let id = entry.record.id.clone();
    let at = UnixTimestamp::new(now);
    let reference = |value: &str| ReferenceId::new(value).map_err(invalid_input);
    if curate {
        let references = |field: &str| {
            receipt[field]
                .as_array()
                .ok_or(SessionError::InvalidInput)?
                .iter()
                .map(|value| reference(value.as_str().ok_or(SessionError::InvalidInput)?))
                .collect::<Result<Vec<_>, _>>()
        };
        let execution = VerifiedExecution {
            memory_id: id.clone(),
            runtime: reference("connector-session")?,
            trace: entry.record.source_snapshot.clone(),
            evaluation: reference(evidence.id().as_str())?,
            validation: reference(validation)?,
            label_basis: reference(label)?,
            evidence: references("evidence")?
                .into_iter()
                .map(|value| EvidenceId::new(value.as_str()).map_err(invalid_input))
                .collect::<Result<Vec<_>, _>>()?,
            signals: references("facts")?
                .into_iter()
                .map(|value| {
                    FactId::new(value.as_str())
                        .map(FingerprintSignal::Fact)
                        .map_err(invalid_input)
                })
                .collect::<Result<Vec<_>, _>>()?,
            semantic_hint: None,
        };
        if entry.state == CurationState::Pending {
            entry = memory
                .curate(
                    scope,
                    &id,
                    entry.revision,
                    MemoryChange {
                        action: MemoryAction::Validate,
                        reason: reference("verified-session-curation")?,
                        at,
                        replacement: None,
                        successor: None,
                    },
                )
                .map_err(memory_error)?;
        }
        let store =
            PostgresExperienceStore::from_pool(repository.database(), RetentionPolicy::default())
                .map_err(|_| SessionError::StorageUnavailable)?;
        store
            .record_verified(&memory, scope, at, execution)
            .map_err(experience_error)?;
    }
    Ok(experience_receipt(&entry, inserted, evidence))
}

pub(super) struct VerifiedOutcome<'a> {
    pub scope: &'a gateway_domain::ContextScopeId,
    pub run: &'a gateway_application::sessions::RunId,
    pub evidence: &'a gateway_application::sessions::RecordRef,
    pub validation: &'a str,
    pub label: &'a str,
    pub observed: i64,
    pub retention: u32,
}

impl VerifiedOutcome<'_> {
    pub(super) fn record(
        self,
        memory: &mut MemoryApplication<PostgresMemoryStore>,
        now: i64,
        curate: bool,
    ) -> Result<(MemoryEntry, bool), SessionError> {
        let Self {
            scope,
            run,
            evidence,
            validation,
            label,
            observed,
            retention,
        } = self;
        let expires = observed
            .checked_add(i64::from(retention))
            .ok_or(SessionError::LimitExceeded)?;
        if now < observed || now >= expires {
            return Err(SessionError::StaleRevision);
        }
        let reference = |value: &str| ReferenceId::new(value).map_err(invalid_input);
        let source = reference(evidence.id().as_str())?;
        let id = reference(&format!("experience-{}", run.as_str()))?;
        let digest = ContentDigest::new(&evidence.digest()[7..]).map_err(invalid_input)?;
        let record = ExperienceRecord {
            schema_version: MEMORY_SCHEMA_VERSION,
            id: id.clone(),
            scope: scope.clone(),
            provenance: ProvenanceId::new(source.as_str()).map_err(invalid_input)?,
            source_snapshot: source.clone(),
            source_version: NonEmptyText::new(evidence.revision().as_str())
                .map_err(invalid_input)?,
            source_digest: digest,
            created_at: UnixTimestamp::new(now),
            observed_at: UnixTimestamp::new(observed),
            valid_from: UnixTimestamp::new(observed),
            expires_at: UnixTimestamp::new(expires),
            max_age_seconds: u64::from(retention),
            quality: QualityMetadata::new(
                TrustClass::DerivedAssessment,
                SensitivityClass::Normal,
                Confidence::score(1.0).map_err(invalid_input)?,
                FreshnessStatus::Fresh,
                Uncertainty::None,
            ),
            validation: Some(reference(validation)?),
            outcome: Some(NonEmptyText::new("SUCCESS").map_err(invalid_input)?),
            label_basis: Some(reference(label)?),
            payload: Some(MemoryPayload::Reference(source)),
        };
        let at = UnixTimestamp::new(now);
        let newly_admitted = if curate {
            None
        } else {
            match memory.admit(record.clone(), reference("verified-session-handoff")?, at) {
                Ok(entry) => Some(entry),
                Err(
                    MemoryError::Duplicate | MemoryError::Conflict | MemoryError::RevisionConflict,
                ) => None,
                Err(error) => return Err(memory_error(error)),
            }
        };
        let inserted = newly_admitted.is_some();
        let entry = match newly_admitted {
            Some(entry) => entry,
            None => {
                let entry = memory
                    .store()
                    .get(scope, &id)
                    .map_err(|_| SessionError::StorageUnavailable)?
                    .ok_or(SessionError::StaleRevision)?;
                let mut expected = record;
                expected.created_at = entry.record.created_at;
                if entry.record != expected {
                    return Err(SessionError::StaleRevision);
                }
                entry
            }
        };
        Ok((entry, inserted))
    }
}

fn memory_error(error: MemoryError) -> SessionError {
    match error {
        MemoryError::Storage => SessionError::StorageUnavailable,
        MemoryError::RevisionConflict | MemoryError::Ineligible(_) => SessionError::StaleRevision,
        _ => SessionError::AuthorityDenied,
    }
}

fn seconds(milliseconds: u64) -> Result<i64, SessionError> {
    (milliseconds / 1000).try_into().map_err(invalid_input)
}

fn experience_receipt(
    entry: &MemoryEntry,
    inserted: bool,
    evidence: &gateway_application::sessions::RecordRef,
) -> Value {
    json!({"contract":"cg.session-experience-handoff","contract_version":"1.0",
           "experience":entry.record.id,"revision":entry.revision,"inserted":inserted,
           "pending_curation":entry.state == CurationState::Pending,"evidence":evidence})
}

fn experience_error(error: PostgresExperienceError) -> SessionError {
    match error {
        PostgresExperienceError::Ineligible | PostgresExperienceError::Unverified => {
            SessionError::AuthorityDenied
        }
        PostgresExperienceError::Conflict => SessionError::StaleRevision,
        PostgresExperienceError::Capacity => SessionError::LimitExceeded,
        _ => SessionError::StorageUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistence_diagnostics_distinguish_denial_conflict_capacity_and_storage() {
        use PostgresExperienceError as P;
        use SessionError as S;
        for (error, expected) in [
            (P::Conflict, S::StaleRevision),
            (P::Capacity, S::LimitExceeded),
            (P::Storage, S::StorageUnavailable),
            (P::Ineligible, S::AuthorityDenied),
            (P::Unverified, S::AuthorityDenied),
        ] {
            assert_eq!(experience_error(error), expected);
        }
        assert_eq!(memory_error(MemoryError::ScopeMismatch), S::AuthorityDenied);
        assert_eq!(
            memory_error(MemoryError::RevisionConflict),
            S::StaleRevision
        );
        assert_eq!(memory_error(MemoryError::Storage), S::StorageUnavailable);
    }
}
