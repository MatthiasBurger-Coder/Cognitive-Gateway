//! Opt-in CG-24 selection for one native session step.
use super::{SessionAdmission, observed_goal::definitions::ReadonlyDefinitions, read};
use gateway_application::sessions::{
    ArtifactStoragePort, DispatchKnowledge, RecordKind, RecordRef, SessionCheckpoint, SessionError,
    SessionId, SessionJournalPort, SessionProcedureBinding, SessionRepositoryPort, SessionState,
    content_reference, decode_effect_after, load_prepared_before_historical,
    scoped_snapshots::{CompleteScopedSnapshot, SnapshotPhase},
};
use gateway_domain::{
    ContextScopeId, Evidence, EvidenceRelation, ObservationEvidenceSet, SubjectPath, TypedValue,
    learning::{FingerprintSignal, LearnedProcedure},
    procedure_promotion::{ExecutionMode, ProcedureVersion, PromotionJournal},
};
use gateway_registry::learned_procedures::LearnedProcedureRegistry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[cfg(test)]
#[path = "../../../../tests/support/procedure_promotion.rs"]
mod promotion_fixture;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProcedureAdmission {
    journal: PathBuf,
    version: ProcedureVersion,
    reference_session: SessionId,
}

impl ProcedureAdmission {
    fn binding(&self) -> Result<SessionProcedureBinding, SessionError> {
        let bytes = serde_json::to_vec(self).map_err(|_| SessionError::InvalidInput)?;
        Ok(SessionProcedureBinding {
            version: self.version.clone(),
            registration: content_reference("session-procedure", &bytes)?,
        })
    }

    fn resolve(
        &self,
        scope: &ContextScopeId,
        require_active: bool,
    ) -> Result<LearnedProcedure, SessionError> {
        if !self.journal.is_absolute() {
            return Err(SessionError::InvalidInput);
        }
        let path = self.journal.to_str().ok_or(SessionError::InvalidInput)?;
        let document = read(path, 1_048_575)?;
        let journal: PromotionJournal =
            serde_json::from_str(&document).map_err(|_| SessionError::InvalidInput)?;
        let registry = LearnedProcedureRegistry::from_journal(&journal)
            .map_err(|_| SessionError::AuthorityDenied)?;
        let entry = registry
            .get(&self.version)
            .ok_or(SessionError::StaleRevision)?;
        let procedure = entry.procedure();
        if procedure.fingerprint().scope() != scope {
            return Err(SessionError::ScopeDenied);
        }
        if require_active {
            let now = super::observed_goal::current_time_ms()? / 1_000;
            registry
                .eligible(
                    &self.version,
                    scope,
                    &self.version.id,
                    ExecutionMode::Active,
                    i64::try_from(now).map_err(|_| SessionError::LimitExceeded)?,
                )
                .map_err(|_| SessionError::AuthorityDenied)?;
        }
        Ok(procedure.clone())
    }

    pub(super) fn select(
        &self,
        session: &SessionAdmission,
        checkpoint: &SessionCheckpoint,
        repository: &crate::session_store::PostgresSessionStore,
    ) -> Result<SessionProcedureBinding, SessionError> {
        let goal = checkpoint
            .goal
            .as_connector()
            .ok_or(SessionError::UnsupportedCapability)?;
        let runtime = session.connector_runtime(checkpoint)?;
        let procedure = self.resolve(checkpoint.goal.scope(), true)?;
        let [step] = procedure.steps() else {
            return Err(SessionError::UnsupportedCapability);
        };
        if goal.steps().len() != 1
            || !runtime.effect_after
            || runtime.complete_before.is_none()
            || runtime.effect_inventory.len() != 1
            || !runtime.effect_inventory.contains(step.capability())
        {
            return Err(SessionError::UnsupportedCapability);
        }
        self.reference_checkpoint(repository, checkpoint, &procedure)?;
        self.binding()
    }

    fn reference_checkpoint(
        &self,
        repository: &crate::session_store::PostgresSessionStore,
        checkpoint: &SessionCheckpoint,
        procedure: &LearnedProcedure,
    ) -> Result<SessionCheckpoint, SessionError> {
        let prior = repository
            .load(&checkpoint.owner, &self.reference_session)?
            .checkpoint;
        if prior.goal.scope() != checkpoint.goal.scope() || prior.owner != checkpoint.owner {
            return Err(SessionError::ScopeDenied);
        }
        let proof = prior
            .snapshot
            .final_evidence
            .as_ref()
            .ok_or(SessionError::InvalidInteraction)?;
        let experience = format!("experience-{}", prior.snapshot.run.as_str());
        if prior.snapshot.state != SessionState::Completed
            || prior.snapshot.dispatch_knowledge != DispatchKnowledge::Verified
            || prior
                .goal
                .as_connector()
                .is_none_or(|goal| goal.steps().len() != 1)
            || prior.prepared_before.is_none()
            || prior
                .effect_claim
                .as_ref()
                .and_then(|effect| effect.after.as_ref())
                .is_none()
            || !procedure.experience().iter().any(|basis| {
                let reference = basis.memory();
                reference.id.as_str() == experience
                    && &reference.scope == prior.goal.scope()
                    && reference.source_snapshot.as_str() == proof.id().as_str()
                    && Some(reference.source_digest.as_str())
                        == proof.digest().strip_prefix("sha256:")
            })
        {
            return Err(SessionError::AuthorityDenied);
        }
        if repository.record_kind(&prior.owner, proof)? != RecordKind::Evidence
            || content_reference(
                proof.id().as_str(),
                &repository.load_artifact(&prior.owner, proof)?,
            )? != *proof
        {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(prior)
    }
}

pub(super) fn selected(
    config: &SessionAdmission,
    checkpoint: &SessionCheckpoint,
    require_active: bool,
) -> Result<Option<LearnedProcedure>, SessionError> {
    let Some(binding) = &checkpoint.procedure else {
        return Ok(None);
    };
    let admission = config
        .procedure
        .as_ref()
        .ok_or(SessionError::AuthorityDenied)?;
    if admission.binding()? != *binding {
        return Err(SessionError::StaleRevision);
    }
    admission
        .resolve(checkpoint.goal.scope(), require_active)
        .map(Some)
}

pub(super) fn validate_step(
    procedure: &LearnedProcedure,
    definitions: &ReadonlyDefinitions,
) -> Result<(), SessionError> {
    let [step] = procedure.steps() else {
        return Err(SessionError::UnsupportedCapability);
    };
    let command = &definitions.command;
    let mapping = &command.projection.mapping;
    let workflow = command
        .catalog
        .workflow(&mapping.workflow)
        .ok_or(SessionError::AuthorityDenied)?;
    if mapping.process.id().as_str() != step.process().id().as_str()
        || mapping.process.version().to_string() != step.process().version().to_string()
        || mapping.process.digest().as_str() != step.process().digest().as_str()
        || workflow.policy_id() != step.policy()
        || definitions.runtime.effect_inventory.len() != 1
        || !definitions
            .runtime
            .effect_inventory
            .contains(step.capability())
        || !command
            .authority
            .capabilities
            .contains_key(step.capability())
    {
        return Err(SessionError::AuthorityDenied);
    }
    for signal in procedure.fingerprint().signals() {
        let current = match signal {
            FingerprintSignal::OperatingMode(mode) => {
                *mode == command.policy_context.operating_mode
            }
            FingerprintSignal::Capability(cap) => command.authority.capabilities.contains_key(cap),
            FingerprintSignal::Fact(_) => continue,
        };
        if !current {
            return Err(SessionError::AuthorityDenied);
        }
    }
    Ok(())
}

pub(super) fn validate_evidence(
    config: &SessionAdmission,
    repository: &crate::session_store::PostgresSessionStore,
    checkpoint: &SessionCheckpoint,
    procedure: &LearnedProcedure,
    snapshot: &CompleteScopedSnapshot,
) -> Result<(), SessionError> {
    let admission = config
        .procedure
        .as_ref()
        .ok_or(SessionError::AuthorityDenied)?;
    let prior = admission.reference_checkpoint(repository, checkpoint, procedure)?;
    let historical = match snapshot.binding().phase {
        SnapshotPhase::Before => load_prepared_before_historical(repository, &prior)?,
        SnapshotPhase::After => {
            let before = prior
                .prepared_before
                .as_ref()
                .ok_or(SessionError::InvalidState)?;
            let effect = prior
                .effect_claim
                .as_ref()
                .ok_or(SessionError::InvalidState)?;
            let after = effect.after.as_ref().ok_or(SessionError::InvalidState)?;
            decode_effect_after(
                effect,
                before,
                &load_after(repository, &prior, &after.record)?,
            )?
        }
    };
    let ([expected], [current]) = (historical.acquisitions(), snapshot.acquisitions()) else {
        return Err(SessionError::InvalidInteraction);
    };
    if historical.universe().pin != snapshot.universe().pin
        || historical.profile().pin != snapshot.profile().pin
        || expected.request.target != current.request.target
        || expected.request.capability != current.request.capability
        || expected.request.arguments != current.request.arguments
        || expected.observation.source != current.observation.source
        || expected.observation.metadata.object_reference
            != current.observation.metadata.object_reference
        || expected.observation.metadata.authenticated_source
            != current.observation.metadata.authenticated_source
    {
        return Err(SessionError::ScopeDenied);
    }
    validate_requirements(
        procedure,
        expected.batch.records(),
        current.batch.records(),
        snapshot.binding().phase,
    )
}

fn load_after(
    repository: &crate::session_store::PostgresSessionStore,
    prior: &SessionCheckpoint,
    record: &RecordRef,
) -> Result<Vec<u8>, SessionError> {
    if repository.record_kind(&prior.owner, record)? != RecordKind::CompleteAfter {
        return Err(SessionError::InvalidInteraction);
    }
    repository.load_artifact(&prior.owner, record)
}

fn validate_requirements(
    procedure: &LearnedProcedure,
    expected: &ObservationEvidenceSet,
    current: &ObservationEvidenceSet,
    phase: SnapshotPhase,
) -> Result<(), SessionError> {
    if phase == SnapshotPhase::Before {
        for id in procedure.required_observations() {
            let observation = expected
                .observations()
                .iter()
                .find(|item| item.id() == id)
                .ok_or(SessionError::InvalidInteraction)?;
            if !current.observations().iter().any(|item| {
                item.subject() == observation.subject() && item.value() == observation.value()
            }) {
                return Err(SessionError::InvalidInteraction);
            }
        }
        for signal in procedure.fingerprint().signals() {
            let FingerprintSignal::Fact(id) = signal else {
                continue;
            };
            let fact = expected
                .facts()
                .iter()
                .find(|item| item.id() == id)
                .ok_or(SessionError::InvalidInteraction)?;
            if !current.facts().iter().any(|item| {
                item.subject() == fact.subject()
                    && item.value() == fact.value()
                    && item.polarity() == fact.polarity()
            }) {
                return Err(SessionError::InvalidInteraction);
            }
        }
    }
    let required = if phase == SnapshotPhase::After {
        procedure.verification_evidence()
    } else {
        procedure.required_evidence()
    };
    for id in required {
        let evidence = expected
            .evidence()
            .iter()
            .find(|item| item.id() == id)
            .ok_or(SessionError::InvalidInteraction)?;
        let claims =
            supported_claims(expected, evidence).ok_or(SessionError::InvalidInteraction)?;
        if !current.evidence().iter().any(|item| {
            item.kind() == evidence.kind()
                && supported_claims(current, item).as_ref() == Some(&claims)
        }) {
            return Err(SessionError::InvalidInteraction);
        }
    }
    Ok(())
}

fn supported_claims<'a>(
    records: &'a ObservationEvidenceSet,
    evidence: &Evidence,
) -> Option<BTreeSet<(&'a SubjectPath, &'a TypedValue)>> {
    evidence
        .links()
        .iter()
        .map(|link| {
            let fact = records
                .facts()
                .iter()
                .find(|fact| fact.id() == link.fact())?;
            (link.relation() == EvidenceRelation::Supports
                && fact.polarity() == gateway_domain::AssertionPolarity::Affirmed)
                .then(|| (fact.subject(), fact.value()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_domain::{
        AssertionPolarity, ContentDigest, EvidenceContent, EvidenceId, EvidenceKind, EvidenceLink,
        Fact, FactId, Observation, ObservationId, Provenance, ProvenanceId, SourceId, SourceKind,
        procedure_promotion::PromotionCommand,
    };

    fn observation_records(
        observation: &str,
        fact: &str,
        evidence: &str,
        value: bool,
    ) -> ObservationEvidenceSet {
        let subject = SubjectPath::new(["state", "ready"]).unwrap();
        let value = TypedValue::Boolean(value);
        let provenance = ProvenanceId::new("read-identity").unwrap();
        let observation_id = ObservationId::new(observation).unwrap();
        let fact_id = FactId::new(fact).unwrap();
        ObservationEvidenceSet::new(
            vec![
                Provenance::new(
                    provenance.clone(),
                    SourceKind::Tool,
                    SourceId::new("fixture-source").unwrap(),
                    "fixture-object",
                )
                .unwrap(),
            ],
            vec![
                Observation::new(
                    observation_id.clone(),
                    subject.clone(),
                    value.clone(),
                    provenance.clone(),
                )
                .unwrap(),
            ],
            vec![
                Fact::new(
                    fact_id.clone(),
                    subject,
                    value,
                    AssertionPolarity::Affirmed,
                    vec![observation_id],
                )
                .unwrap(),
            ],
            vec![
                Evidence::new(
                    EvidenceId::new(evidence).unwrap(),
                    EvidenceKind::ToolOutput,
                    "Fixture observation",
                    EvidenceContent::inline("fixture").unwrap(),
                    provenance,
                    vec![EvidenceLink::new(fact_id, EvidenceRelation::Supports)],
                )
                .unwrap(),
            ],
        )
        .unwrap()
    }

    #[test]
    fn reuse_matches_evidence_across_dispatch_ids_and_rejects_changed_claims() {
        let procedure = promotion_fixture::procedure(1);
        let before = observation_records("observation-1", "fact-1", "evidence-1", false);
        let after = observation_records(
            "previous-after",
            "previous-verified",
            "verification-1",
            true,
        );
        let current_before = observation_records("new-read", "new-fact", "new-evidence", false);
        let current_after = observation_records("new-after", "new-verified", "new-proof", true);
        assert_eq!(
            validate_requirements(&procedure, &before, &current_before, SnapshotPhase::Before),
            Ok(())
        );
        assert_eq!(
            validate_requirements(&procedure, &after, &current_after, SnapshotPhase::After),
            Ok(())
        );
        assert_eq!(
            validate_requirements(&procedure, &before, &current_after, SnapshotPhase::Before),
            Err(SessionError::InvalidInteraction)
        );
        assert_eq!(
            validate_requirements(&procedure, &after, &current_before, SnapshotPhase::After),
            Err(SessionError::InvalidInteraction)
        );
        assert_eq!(
            validate_requirements(
                &procedure,
                &current_before,
                &current_before,
                SnapshotPhase::Before
            ),
            Err(SessionError::InvalidInteraction)
        );
    }

    #[test]
    fn reuse_checks_reloaded_registry_and_keeps_revoked_definition_for_readback() {
        use promotion_fixture::{History, id, procedure};

        let scope = procedure(1).fingerprint().scope().clone();
        let mut history = History::default();
        let version = history.discover(1);
        history.canary(&version, 20);
        history.success(&version, 21, "verified-canary");
        history.push(
            22,
            PromotionCommand::Activate {
                procedure: version.clone(),
            },
        );
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let journal = std::env::temp_dir().join(format!("cg-session-promotion-{nonce}.json"));
        let save = |history: &History| {
            std::fs::write(&journal, serde_json::to_vec(&history.journal).unwrap()).unwrap();
        };
        save(&history);
        let admission = ProcedureAdmission {
            journal: journal.clone(),
            version: version.clone(),
            reference_session: SessionId::new("verified-reference").unwrap(),
        };
        assert_eq!(
            ProcedureVersion::of(&admission.resolve(&scope, true).unwrap()),
            version
        );
        assert_eq!(
            admission.resolve(&ContextScopeId::new("foreign-project").unwrap(), true),
            Err(SessionError::ScopeDenied)
        );
        let mut stale = admission.clone();
        stale.version.digest = ContentDigest::new("f".repeat(64)).unwrap();
        assert_eq!(
            stale.resolve(&scope, true),
            Err(SessionError::StaleRevision)
        );

        history.push(
            23,
            PromotionCommand::Disable {
                procedure: version.clone(),
                reason: id("operator-withdrawal"),
            },
        );
        save(&history);
        assert_eq!(
            admission.resolve(&scope, true),
            Err(SessionError::AuthorityDenied)
        );
        assert_eq!(
            ProcedureVersion::of(&admission.resolve(&scope, false).unwrap()),
            version
        );
        std::fs::remove_file(journal).unwrap();
    }
}
