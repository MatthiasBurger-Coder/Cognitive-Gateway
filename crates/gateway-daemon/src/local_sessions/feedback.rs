//! Deliberate user input only. These journals are never execution evidence.
use super::{
    curation::{Policy, digest, verify_signature},
    *,
};
use gateway_domain::{ContextScopeId, ReferenceId};
use serde::Serialize;

type FeedbackResult<T> = Result<T, SessionError>;
const RETENTION: i64 = 30 * 24 * 60 * 60;
const DENIED: SessionError = SessionError::AuthorityDenied;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Style {
    Concise,
    Detailed,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rules {
    user_key: Vec<u8>,
    styles: Vec<Style>,
    corrections: bool,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Purpose {
    Preference,
    Correction,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "purpose", rename_all = "snake_case", deny_unknown_fields)]
enum Proposal {
    Preference {
        style: Style,
    },
    Correction {
        advice_digest: String,
        expires_at: i64,
        recommended_at: i64,
    },
}

impl Proposal {
    fn purpose(&self) -> Purpose {
        match self {
            Self::Preference { .. } => Purpose::Preference,
            Self::Correction { .. } => Purpose::Correction,
        }
    }

    fn permitted(&self, rules: &Rules, now: i64) -> bool {
        match self {
            Self::Preference { style } => rules.styles.contains(style),
            Self::Correction {
                advice_digest,
                expires_at,
                recommended_at,
            } => {
                rules.corrections
                    && *expires_at > 0
                    && expires_at <= recommended_at
                    && *recommended_at <= now
                    && advice_digest.len() == 64
                    && advice_digest
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9'|b'a'..=b'f'))
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Preview {
        proposal: Proposal,
    },
    Inspect {
        purpose: Purpose,
    },
    Use {
        purpose: Purpose,
        task: ReferenceId,
    },
    Apply {
        statement: Value,
        signature: Vec<u8>,
    },
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    revision: u64,
    last: String,
    authority: String,
    proposal: Option<Proposal>,
    confirmed: i64,
    approved: bool,
}

impl Entry {
    fn live(&self, now: i64) -> bool {
        self.proposal.is_some()
            && (self.confirmed..self.confirmed.saturating_add(RETENTION)).contains(&now)
    }
}

fn kind(owner: &OwnerBinding, purpose: Purpose) -> String {
    format!("feedback-v1-{}", digest(&json!([owner, purpose])))
}

pub(super) fn tombstone() -> FeedbackResult<String> {
    serde_json::to_string(&Entry::default()).map_err(invalid_input)
}

pub(super) fn kinds(owner: &OwnerBinding) -> [String; 2] {
    [Purpose::Preference, Purpose::Correction].map(|purpose| kind(owner, purpose))
}

// #485 reads only counts, in the same repeatable-read transaction as the funnel.
pub(crate) fn status(
    tx: &mut postgres::Transaction<'_>,
    owner: &OwnerBinding,
    scope: &str,
    now: i64,
) -> FeedbackResult<Value> {
    let mut confirmed = 0;
    let mut pending = 0;
    for purpose in [Purpose::Preference, Purpose::Correction] {
        let row = tx
            .query_opt(
                "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
                &[&scope, &kind(owner, purpose)],
            )
            .map_err(|_| SessionError::StorageUnavailable)?;
        if let Some(row) = row {
            let entry: Entry =
                serde_json::from_str(crate::cognitive_store::verified_payload(&row)?.0)
                    .map_err(invalid_input)?;
            if entry.live(now) {
                confirmed += 1;
                pending += i32::from(!entry.approved);
            }
        }
    }
    Ok(json!({"confirmed":confirmed,"pending_review":pending}))
}

struct Service<'a> {
    owner: &'a OwnerBinding,
    scope: &'a ContextScopeId,
    policy: &'a Policy,
    rules: &'a Rules,
    workspace: &'a str,
}

impl Service<'_> {
    fn authority(&self) -> Value {
        json!({"contract":"cg.feedback.v1","scope":self.scope,"owner":self.owner,
            "workspace":digest(&json!(self.workspace)), "policy":self.policy.policy,
            "reviewer":self.policy.reviewer,
            "keys":digest(&json!([self.rules.user_key,self.policy.public_key]))})
    }

    fn statement(
        &self,
        entry: &Entry,
        purpose: Purpose,
        action: &str,
        proposal: Option<&Proposal>,
        at: i64,
    ) -> Value {
        json!({"authority":self.authority(),"purpose":purpose,"action":action,"proposal":proposal,
            "revision":entry.revision,"previous":entry.last,"issued_at":at,
            "retention_seconds":RETENTION,"effect":"advisory_only"})
    }

    fn read(&self, entry: &Entry, request: &Request, now: i64) -> FeedbackResult<Value> {
        match request {
            Request::Preview { proposal } => {
                if !proposal.permitted(self.rules, now) {
                    return Err(DENIED);
                }
                Ok(self.statement(entry, proposal.purpose(), "confirm", Some(proposal), now))
            }
            Request::Inspect { purpose } => {
                let mut out = json!({"revision":entry.revision,"active":entry.live(now)});
                if entry.live(now) {
                    out["proposal"] = json!(entry.proposal);
                    out["approved"] = json!(entry.approved);
                    out["expires_at"] = json!(entry.confirmed + RETENTION);
                    out["withdraw"] = self.statement(entry, *purpose, "withdraw", None, now);
                    if !entry.approved && *purpose == Purpose::Correction {
                        for action in ["approve", "reject"] {
                            out[action] = self.statement(entry, *purpose, action, None, now);
                        }
                    }
                }
                Ok(out)
            }
            Request::Use { purpose, task } => {
                let advice = entry
                    .proposal
                    .as_ref()
                    .filter(|p| {
                        entry.live(now)
                            && entry.approved
                            && p.purpose() == *purpose
                            && p.permitted(self.rules, now)
                            && entry.authority == digest(&self.authority())
                    })
                    .map(|p| match p {
                        Proposal::Preference { style } => json!({"review_style":style}),
                        Proposal::Correction { .. } => json!({"check_expiry_before_reuse":true}),
                    });
                Ok(
                    json!({"task":task,"revision":entry.revision,"advisory_only":true,"advice":advice}),
                )
            }
            Request::Apply { .. } => Err(SessionError::InvalidInput),
        }
    }

    fn apply(
        &self,
        entry: &mut Entry,
        purpose: Purpose,
        statement: &Value,
        signature: &[u8],
        now: i64,
    ) -> FeedbackResult<Value> {
        let action = statement["action"].as_str().ok_or(DENIED)?;
        let key = match action {
            "confirm" | "withdraw" => &self.rules.user_key,
            "approve" | "reject" => &self.policy.public_key,
            _ => return Err(DENIED),
        };
        verify_signature(key, statement.to_string().as_bytes(), signature)?;
        let hash = digest(statement);
        let receipt = |revision: u64| json!({"revision":revision,"receipt":hash});
        if entry.last == hash {
            return Ok(receipt(entry.revision));
        }
        let issued = statement["issued_at"].as_i64().ok_or(DENIED)?;
        let proposal: Option<Proposal> =
            serde_json::from_value(statement["proposal"].clone()).map_err(invalid_input)?;
        if !(0..300).contains(&now.saturating_sub(issued))
            || self.statement(entry, purpose, action, proposal.as_ref(), issued) != *statement
        {
            return Err(SessionError::StaleRevision);
        }
        match (action, proposal) {
            ("confirm", Some(p)) if p.purpose() == purpose && p.permitted(self.rules, now) => {
                entry.confirmed = now;
                entry.authority = digest(&self.authority());
                entry.approved = purpose == Purpose::Preference;
                entry.proposal = Some(p);
            }
            ("withdraw", None) if entry.proposal.is_some() => {
                entry.proposal = None;
                entry.approved = false;
            }
            ("approve" | "reject", None)
                if purpose == Purpose::Correction
                    && !entry.approved
                    && entry.live(now)
                    && entry.authority == digest(&self.authority()) =>
            {
                if action == "approve" {
                    if !entry
                        .proposal
                        .as_ref()
                        .is_some_and(|p| p.permitted(self.rules, now))
                    {
                        return Err(DENIED);
                    }
                    entry.approved = true;
                } else {
                    entry.proposal = None;
                }
            }
            _ => return Err(DENIED),
        }
        entry.last = hash.clone();
        entry.revision = entry
            .revision
            .checked_add(1)
            .ok_or(SessionError::LimitExceeded)?;
        Ok(receipt(entry.revision))
    }

    fn execute(&self, store: &CognitiveStore, request: Request) -> FeedbackResult<Value> {
        let purpose = match &request {
            Request::Preview { proposal } => proposal.purpose(),
            Request::Inspect { purpose } | Request::Use { purpose, .. } => *purpose,
            Request::Apply { statement, .. } => {
                serde_json::from_value(statement["purpose"].clone()).map_err(invalid_input)?
            }
        };
        let key = kind(self.owner, purpose);
        if let Request::Apply {
            statement,
            signature,
        } = request
        {
            return store.transact(&key, &Entry::default(), |entry| {
                self.apply(
                    entry,
                    purpose,
                    &statement,
                    &signature,
                    crate::session_store::now_seconds()?,
                )
            });
        }
        store.inspect(&key, |row| {
            let entry = row
                .map(|(payload, _)| serde_json::from_str(payload).map_err(invalid_input))
                .transpose()?
                .unwrap_or_default();
            self.read(&entry, &request, crate::session_store::now_seconds()?)
        })
    }
}

/// Private launcher boundary. No prompts, client overrides or arbitrary actions.
pub fn operate(admission: &str, request: &str) -> FeedbackResult<Value> {
    let cwd = std::env::current_dir().map_err(|_| DENIED)?;
    let root = cwd.to_str().ok_or(DENIED)?;
    let private = |path: &str| {
        if !std::path::Path::new(path).is_absolute() {
            return Err(DENIED);
        }
        read(path, 1_048_575)
    };
    let definition = private(admission)?;
    definition_json::parse(&definition)?;
    let resolver = LocalWorkspaceResolver::from_json(&definition).map_err(error)?;
    let binding = resolver
        .resolve(&WorkspaceReference {
            working_directory: root.to_owned(),
            repository: root.to_owned(),
        })
        .map_err(error)?;
    let owner = binding_owner(&binding)?;
    let config = resolver
        .host(&binding)
        .map_err(error)?
        .sessions
        .filter(|s| s.enabled && s.issuers.contains(&owner.principal))
        .ok_or(DENIED)?;
    let policy = config.experience_review.as_ref().ok_or(DENIED)?;
    let _guard = erasure::guard(&config.store_file, binding.canonical_scope.as_str(), &owner)?;
    let rules = policy.feedback.as_ref().ok_or(DENIED)?;
    if policy.reviewer == owner.principal
        || rules.user_key == policy.public_key
        || rules.user_key.len() != 32
        || policy.public_key.len() != 32
    {
        return Err(DENIED);
    }
    let database = private(config.store_file.to_str().ok_or(DENIED)?)?;
    let store = CognitiveStore::connect(database.trim(), binding.canonical_scope.clone())?;
    let input = definition_json::parse(&private(request)?)?;
    let service = Service {
        owner: &owner,
        scope: &binding.canonical_scope,
        policy,
        rules,
        workspace: root,
    };
    service.execute(
        &store,
        serde_json::from_value(input).map_err(invalid_input)?,
    )
}

#[test]
fn preference_lifetime_is_exclusive_and_never_starts_early() {
    let entry = Entry {
        confirmed: 10,
        proposal: Some(Proposal::Preference {
            style: Style::Concise,
        }),
        ..Entry::default()
    };
    assert!(!entry.live(9));
    assert!(entry.live(10));
    assert!(entry.live(10 + 2_592_000 - 1));
    assert!(!entry.live(10 + 2_592_000));
}
