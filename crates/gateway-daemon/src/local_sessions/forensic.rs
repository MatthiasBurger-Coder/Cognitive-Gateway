//! Operator-only projection from a private snapshot. No client route or replay.
use crate::codex_workspace::LocalWorkspaceResolver;
use gateway_application::{
    codex::{WorkspaceReference, WorkspaceResolver},
    forensics::{ForensicPort, Gap, MAX_BYTES, RepairDecision, Timeline, project},
    observation::Client,
    sessions::development::Assignment,
};
use serde::Deserialize;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    assignment: Assignment,
    client: Client,
    admission: String,
    workspace: String,
    trace: String,
    trace_sha256: String,
    expires_at: u64,
    revoked: bool,
}

fn private(path: &Path) -> Result<String, Gap> {
    if !path.is_absolute() {
        return Err(Gap::Denied);
    }
    super::read(path.to_str().ok_or(Gap::Invalid)?, MAX_BYTES as u64).map_err(|_| Gap::Missing)
}

impl Profile {
    fn authorize(&self, now: u64) -> Result<(), Gap> {
        if self.version != 1
            || self.revoked
            || now >= self.expires_at
            || !Path::new(&self.workspace).is_absolute()
        {
            return Err(Gap::Denied);
        }
        let definition = private(Path::new(&self.admission))?;
        super::definition_json::parse(&definition).map_err(|_| Gap::Invalid)?;
        let resolver = LocalWorkspaceResolver::from_json(&definition).map_err(|_| Gap::Denied)?;
        let binding = resolver
            .resolve(&WorkspaceReference {
                working_directory: self.workspace.clone(),
                repository: self.workspace.clone(),
            })
            .map_err(|_| Gap::Denied)?;
        if binding.canonical_scope != self.assignment.scope
            || super::binding_owner(&binding).map_err(|_| Gap::Denied)? != self.assignment.owner
            || !resolver
                .host(&binding)
                .map_err(|_| Gap::Denied)?
                .sessions
                .is_some_and(|s| s.enabled && s.issuers.contains(&self.assignment.owner.principal))
        {
            return Err(Gap::Denied);
        }
        Ok(())
    }
}

pub struct Snapshot<'a>(pub &'a Path);
fn now() -> Result<u64, Gap> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Gap::Denied)?
        .as_secs())
}

impl ForensicPort for Snapshot<'_> {
    fn timeline(&self) -> Result<Timeline, Gap> {
        let input = private(self.0)?;
        let profile: Profile = serde_json::from_str(&input).map_err(|_| Gap::Invalid)?;
        profile.authorize(now()?)?;
        let bytes = private(Path::new(&profile.trace))?;
        let timeline = project(
            &profile.assignment,
            profile.client,
            &profile.trace_sha256,
            bytes.as_bytes(),
        )?;
        if private(self.0)? != input {
            return Err(Gap::Denied);
        }
        profile.authorize(now()?)?;
        Ok(timeline)
    }
}

pub fn review(
    path: &Path,
    failed: &Assignment,
    decision: &RepairDecision,
) -> Result<[String; 2], Gap> {
    Snapshot(path).timeline()?.decision(failed, decision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::development::tests::assignment;
    use gateway_application::observation::{Event, ObservationContext, Operation, Outcome};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    fn hash(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn sample(client: Client) -> Vec<Event> {
        let context = ObservationContext {
            binding: ObservationContext::binding(&assignment(), client),
            instance: 7,
            request: 1,
            attempt: 2,
        };
        let row = |sequence, span, parent, operation, outcome: Option<Outcome>| Event {
            context: context.clone(),
            sequence,
            span,
            parent,
            operation,
            outcome,
            elapsed_us: outcome.map(|_| 34),
        };
        vec![
            row(1, 1, None, Operation::Delivery, None),
            row(2, 2, Some(1), Operation::Worker, None),
            row(3, 1, None, Operation::Delivery, Some(Outcome::Timeout)),
            row(4, 2, Some(1), Operation::Worker, Some(Outcome::Returned)),
        ]
    }
    fn bytes(events: &[Event]) -> Vec<u8> {
        events
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes()
    }

    fn render(events: &[Event]) -> Timeline {
        let data = bytes(events);
        project(&assignment(), Client::Pi, &hash(&data), &data).unwrap()
    }

    #[test]
    fn late_result_does_not_replace_delivery_and_restarts_have_no_common_clock() {
        let mut events = sample(Client::Pi);
        let mut concurrent = events.clone();
        for e in &mut concurrent {
            e.context.request = 2;
        }
        events.extend(concurrent);
        let mut restart = sample(Client::Pi);
        for e in &mut restart {
            e.context.instance = 9;
        }
        events.extend(restart);
        events.reverse();
        let timeline = render(&events);
        assert!(timeline.clock_ambiguous);
        assert_eq!(timeline.requests.len(), 3);
        for request in &timeline.requests {
            assert_eq!(request.first_failure, Some(3));
            assert_eq!(request.events[2].outcome, Some(Outcome::Timeout));
            assert!(!request.incomplete);
        }
        let export = serde_json::to_string(&timeline).unwrap();
        assert_eq!(export, serde_json::to_string(&render(&events)).unwrap());
        assert!(!export.contains("operator"));
    }

    #[test]
    fn distinguish_loss_duplicates_conflicting_terminals_and_unknown_outcome() {
        let mut events = sample(Client::Pi);
        events.push(events[3].clone());
        assert!(render(&events).requests[0].duplicate);
        events.last_mut().unwrap().outcome = Some(Outcome::Panic);
        assert!(render(&events).requests[0].conflict);
        events.truncate(3);
        events[2].outcome = Some(Outcome::Unknown);
        let timeline = render(&events);
        assert!(timeline.requests[0].incomplete);
        assert_eq!(timeline.requests[0].first_failure, None);
        events.remove(0);
        assert!(render(&events).requests[0].incomplete);
    }

    #[test]
    fn reject_unpinned_foreign_forged_and_oversized_input() {
        let data = bytes(&sample(Client::Codex));
        let pin = hash(&data);
        let mut foreign = assignment();
        foreign.owner.workspace = gateway_application::sessions::WorkspaceId::new("other").unwrap();
        assert!(matches!(
            project(&foreign, Client::Codex, &pin, &data),
            Err(Gap::Denied)
        ));
        assert!(matches!(
            project(&assignment(), Client::Pi, &pin, &data),
            Err(Gap::Denied)
        ));
        assert!(matches!(
            project(&assignment(), Client::Codex, "", &data),
            Err(Gap::Denied)
        ));
        assert!(project(&assignment(), Client::Codex, &pin, &data).is_ok());
        let mut forged = serde_json::to_value(&sample(Client::Codex)[0]).unwrap();
        forged["arguments"] = json!("canary");
        for bad in [
            serde_json::to_vec(&forged).unwrap(),
            vec![0; MAX_BYTES + 1],
            b"{".to_vec(),
        ] {
            assert!(matches!(
                project(&assignment(), Client::Codex, &hash(&bad), &bad),
                Err(Gap::Invalid)
            ));
        }
        assert!(matches!(
            project(&assignment(), Client::Codex, "", &[]),
            Err(Gap::Missing)
        ));
    }

    #[test]
    fn an_observation_alone_cannot_confirm_a_cause_or_approve_a_repair() {
        let events = sample(Client::Pi);
        let timeline = render(&events);
        let mut record = json!({
            "version":1,"client":"pi","case_ref":timeline.case_ref,"trace_sha256":hash(&bytes(&events)),
            "product":{"reviewer":1,"evidence":hash(b"impact")},
            "engineering":{"reviewer":2,"evidence":hash(b"diagnosis")},
            "qa":{"reviewer":3,"evidence":hash(b"reproduction")},
            "hypotheses":[hash(b"sink"),hash(b"worker")],"counterevidence":hash(b"counter"),
            "regression":hash(b"test"),"rca":hash(b"root cause"),"repair":hash(b"proposal"),
            "confirmed":false,"approved":false
        });
        let assess = |value: &serde_json::Value| {
            timeline.decision(
                &assignment(),
                &serde_json::from_value(value.clone()).unwrap(),
            )
        };
        assert_eq!(assess(&record), Err(Gap::Unresolved));
        record["confirmed"] = json!(true);
        assert_eq!(assess(&record), Err(Gap::Unresolved));
        record["approved"] = json!(true);
        assert_eq!(assess(&record).unwrap()[0], timeline.case_ref);
        // Even a matching attestation cannot promote an orphan terminal.
        let orphan = &events[2..3];
        let partial = render(orphan);
        let mut incomplete = record.clone();
        incomplete["case_ref"] = json!(partial.case_ref);
        incomplete["trace_sha256"] = json!(hash(&bytes(orphan)));
        assert_eq!(
            partial.decision(&assignment(), &serde_json::from_value(incomplete).unwrap()),
            Err(Gap::Unresolved)
        );
        record["qa"]["reviewer"] = json!(1);
        assert_eq!(assess(&record), Err(Gap::Unresolved));
    }

    #[test]
    fn expired_and_revoked_grants_fail_before_file_access() {
        let mut profile = Profile {
            version: 1,
            assignment: assignment(),
            client: Client::Pi,
            admission: String::new(),
            workspace: std::env::current_dir().unwrap().display().to_string(),
            trace: String::new(),
            trace_sha256: String::new(),
            expires_at: 12,
            revoked: false,
        };
        assert_eq!(profile.authorize(12), Err(Gap::Denied));
        profile.revoked = true;
        assert_eq!(profile.authorize(11), Err(Gap::Denied));
    }
}
