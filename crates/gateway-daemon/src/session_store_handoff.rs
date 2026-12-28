//! Operator-only development notes. A consumed generation never dispatches work.
use super::*;
use crate::{cognitive_store::verified_payload, development::Checkout};
use gateway_domain::ReferenceId;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Notes {
    verified: Vec<ReferenceId>,
    decisions: Vec<ReferenceId>,
    questions: Vec<ReferenceId>,
    next: ReferenceId,
}

/// Supplied by the private launcher after it reauthorizes each reference.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    action: String,
    session: SessionId,
    task: ReferenceId,
    git: PathBuf,
    head: String,
    evidence_revision: ReferenceId,
    revision: Revision,
    generation: Revision,
    notes: Option<Notes>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    revision: Revision,
    fence: u64,
    run: RunId,
    head: String,
    evidence_revision: ReferenceId,
    notes: Notes,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Slot {
    generation: u64,
    saved: Option<Saved>,
}

fn check_tree(repo: &str, plan: &Plan) -> Result<(), SessionError> {
    let tree = Checkout {
        root: repo.into(),
        git: plan.git.clone(),
    };
    if plan.head.len() != 40
        || !plan.head.bytes().all(|b| b.is_ascii_hexdigit())
        || tree.read(&["rev-parse", "--show-prefix"])? != b"\n"
        || tree.read(&["rev-parse", "--verify", "HEAD^{commit}"])?
            != format!("{}\n", plan.head).as_bytes()
        || !tree
            .read(&[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ])?
            .is_empty()
        || tree
            .read(&["ls-files", "-v", "-z"])?
            .split(|b| *b == 0)
            .any(|p| !p.is_empty() && !p.starts_with(b"H "))
    {
        return Err(SessionError::StaleRevision);
    }
    Ok(())
}

impl PostgresSessionStore {
    pub(crate) fn handoff(
        &self,
        owner: &OwnerBinding,
        session: &SessionId,
        action: &str,
        repo: &str,
        plan: &Plan,
    ) -> Result<Value, SessionError> {
        if action != plan.action || *session != plan.session {
            return Err(SessionError::AuthorityDenied);
        }
        let current = self.load(owner, session)?;
        if action != "forget-development" {
            check_tree(repo, plan)?;
        }
        let identity = serde_json::to_vec(&(owner, session, repo, &plan.task))
            .map_err(|_| SessionError::InvalidInput)?;
        let key = format!("handoff-v1-{:x}", Sha256::digest(identity));
        let result=self.store.transact_locked(&key,&Slot::default(),|slot,tx,_| {
            let scope=self.store.scope();
            let row=tx.query_one("SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind='task-sessions-v2' FOR SHARE",
                &[&scope.as_str()]).map_err(|_|SessionError::StorageUnavailable)?;
            let journal:Journal=serde_json::from_str(verified_payload(&row)?.0).map_err(|_|SessionError::StorageUnavailable)?;
            journal.validate(scope,&self.consent_authority)?;
            let locked=journal.sessions[journal.index(owner,session)?].typed()?;
            let cp=&locked.checkpoint;
            let s=&cp.snapshot;
            if locked.fence!=current.fence || s.revision!=plan.revision || slot.generation!=plan.generation.value() {
                return Err(SessionError::StaleRevision);
            }
            let generation=plan.generation.next()?.value();
            let mut response=json!({"version":1,"task":plan.task,"generation":generation,"revision":s.revision});
            if action=="forget-development" {
                slot.saved=None;
                slot.generation=generation;
                response["status"]=json!("forgotten");
                return Ok(response);
            }
            if matches!(s.state,SessionState::Dispatching|SessionState::OutcomeUnknown|SessionState::Cancelling)
                || matches!(s.dispatch_knowledge,DispatchKnowledge::Reserved|DispatchKnowledge::Unknown) {
                return Err(SessionError::OutcomeUnknown);
            }
            if s.state.terminal() {return Err(SessionError::InvalidState);}
            let notes=plan.notes.as_ref().ok_or(SessionError::InvalidInput)?;
            if notes.verified.len()+notes.decisions.len()+notes.questions.len()>32
                || !credential_free(&json!(notes)) {
                return Err(SessionError::InvalidInput);
            }
            match action {
                "checkpoint-development" if slot.saved.is_none()=>{
                    slot.saved=Some(Saved{revision:s.revision,fence:locked.fence.value(),run:s.run.clone(),
                        head:plan.head.clone(), evidence_revision:plan.evidence_revision.clone(),notes:notes.clone()});
                    response["status"]=json!("paused");
                }
                "resume-development"=>{
                    let saved=slot.saved.as_ref().ok_or(SessionError::StaleRevision)?;
                    let changed=json!({"session": saved.revision!=s.revision || saved.fence!=locked.fence.value() || saved.run!=s.run,
                        "checkout":saved.head!=plan.head,"evidence":saved.evidence_revision!=plan.evidence_revision || &saved.notes!=notes});
                    if changed.as_object().is_some_and(|fields|fields.values().any(|v|v==true)) {
                        return Ok(json!({"version":1,"status":"reconcile","changed":changed,"generation":slot.generation}));
                    }
                    response["status"]=json!("resumed");
                    response["notes"]=json!(notes);
                    response["state"]=json!(s.state);
                    slot.saved=None;
                }
                _=>return Err(SessionError::InvalidState),
            }
            slot.generation=generation;
            Ok(response)
        })?;
        if action != "forget-development" {
            check_tree(repo, plan)?;
            if self.load(owner, session)?.fence != current.fence {
                return Err(SessionError::StaleRevision);
            }
        }
        Ok(result)
    }
}
