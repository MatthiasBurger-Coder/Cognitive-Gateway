//! Terminal retirement of an admitted learning scope. The selector directory
//! and its fences live outside PostgreSQL and every restorable data adapter.
use super::{
    curation::{digest, verify_signature},
    *,
};
use crate::{
    database::Database,
    trusted_file::{self, Policy::Private},
};
use serde::Serialize;
use std::{collections::BTreeMap, fs::File, path::Path};

mod inventory;

type Result<T> = std::result::Result<T, SessionError>;
const DENIED: SessionError = SessionError::AuthorityDenied;
const STALE: SessionError = SessionError::StaleRevision;
const STORAGE: SessionError = SessionError::StorageUnavailable;

fn identity(scope: &str, owner: &OwnerBinding) -> String {
    digest(&json!([scope, owner]))
}

fn fence(selector: &Path, scope: &str, owner: &OwnerBinding) -> PathBuf {
    selector.with_file_name(format!(".cg-retired-{}", identity(scope, owner)))
}

pub(super) fn guard(selector: &Path, scope: &str, owner: &OwnerBinding) -> Result<File> {
    let f = trusted_file::open(selector, Private).map_err(|_| STORAGE)?;
    File::try_lock_shared(&f).map_err(|_| STORAGE)?;
    match trusted_file::open(&fence(selector, scope, owner), Private) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(f),
        _ => Err(DENIED),
    }
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rules {
    operator_key: Vec<u8>,
    retention: BTreeMap<String, Retention>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Retention {
    evidence_owner: gateway_domain::ReferenceId,
    exception: gateway_domain::ReferenceId,
    physical_purge_by: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    scope: String,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Preview,
    Export {
        manifest: String,
    },
    Fence {
        statement: Value,
        signature: Vec<u8>,
    },
    Resume {
        statement: Value,
        signature: Vec<u8>,
    },
}

fn synced(path: &Path, bytes: &[u8]) -> Result<()> {
    trusted_file::create_private(path, bytes).map_err(|_| STORAGE)?;
    trusted_file::open(path, Private)
        .and_then(|f| f.sync_all())
        .map_err(|_| STORAGE)?;
    sync_parent(path)
}

fn sync_parent(path: &Path) -> Result<()> {
    File::open(path.parent().ok_or(DENIED)?)
        .and_then(|f| f.sync_all())
        .map_err(|_| STORAGE)
}

fn validate(rules: &Rules) -> Result<()> {
    let required = [
        "source",
        "lesson",
        "index",
        "feedback",
        "cache",
        "queue",
        "export",
        "publication",
        "audit",
        "backup",
        "external",
    ];
    if rules.operator_key.len() != 32
        || rules.retention.len() != required.len()
        || !required.iter().all(|k| {
            rules
                .retention
                .get(*k)
                .is_some_and(|v| v.physical_purge_by.is_none_or(|t| t > 0))
        })
    {
        return Err(DENIED);
    }
    Ok(())
}

/// Only private launcher admission can enable this operation or select a store.
pub fn operate(admission: &str, request: &str) -> Result<Value> {
    let private = |path: &str| {
        if !Path::new(path).is_absolute() {
            return Err(DENIED);
        }
        read(path, 1_048_575)
    };
    let definition = private(admission)?;
    definition_json::parse(&definition)?;
    let resolver = LocalWorkspaceResolver::from_json(&definition).map_err(error)?;
    let cwd = std::env::current_dir().map_err(|_| DENIED)?;
    let root = cwd.to_str().ok_or(DENIED)?;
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
    let scope = binding.canonical_scope.as_str();
    let policy = config.experience_review.as_ref().ok_or(DENIED)?;
    let rules = policy.lifecycle.as_ref().ok_or(DENIED)?;
    validate(rules)?;
    if policy.public_key == rules.operator_key {
        return Err(DENIED);
    }
    let input: Request = serde_json::from_value(definition_json::parse(&private(request)?)?)
        .map_err(invalid_input)?;
    let selector = &config.store_file;
    if input.scope != scope || !selector.is_absolute() || selector.starts_with(&cwd) {
        return Err(DENIED);
    }
    let marker = fence(selector, scope, &owner);
    let lock = trusted_file::open(selector, Private).map_err(|_| STORAGE)?;
    lock.try_lock().map_err(|_| STORAGE)?;
    let existing = match trusted_file::open(&marker, Private) {
        Ok(_) => Some(read(marker.to_str().ok_or(DENIED)?, 128)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => return Err(STORAGE),
    };
    let resume = matches!(input.operation, Operation::Resume { .. });
    if existing.is_some() && !resume && !matches!(input.operation, Operation::Fence { .. }) {
        return Err(DENIED);
    }
    let database = private(selector.to_str().ok_or(DENIED)?)?;
    let mut client = Database::parse(database.trim())
        .and_then(|pool| pool.get())
        .map_err(|_| STORAGE)?;
    let mut tx = client
        .build_transaction()
        .isolation_level(postgres::IsolationLevel::Serializable)
        .start()
        .map_err(|_| STORAGE)?;
    let records = inventory::collect(&mut tx, scope, &owner, policy, selector)?;
    let target = identity(scope, &owner);
    let authority = json!({"contract":"cg.retire.v1","target":target,
        "binding":digest(&json!([root,selector,policy.policy,rules.operator_key])),
        "retention":rules.retention,"action":"permanently_disable_and_erase"});
    let plan = json!({"authority":authority,"records":records.pins(),"counts":records.counts(),"dependencies":records.dependencies()});
    let id = digest(&plan);
    match input.operation {
        Operation::Preview => Ok(json!({"manifest":id,"statement":plan,"scope":scope})),
        Operation::Export { manifest } => {
            if manifest != id {
                return Err(STALE);
            }
            let path = selector.with_file_name(format!(".cg-{target}-export-{id}"));
            let export = json!({"contract":"cg.export.v1","manifest":plan,"records":records.data});
            let bytes = serde_json::to_vec(&export).map_err(invalid_input)?;
            if bytes.len() > 67_108_864 {
                return Err(SessionError::LimitExceeded);
            }
            synced(&path, &bytes)?;
            Ok(json!({"export":id,"target":target}))
        }
        Operation::Fence {
            statement,
            signature,
        }
        | Operation::Resume {
            statement,
            signature,
        } => {
            verify_signature(
                &rules.operator_key,
                statement.to_string().as_bytes(),
                &signature,
            )?;
            let receipt = digest(&statement);
            if statement["authority"] != authority {
                return Err(DENIED);
            }
            match existing {
                None if !resume && statement == plan => {
                    // Only a fully synced, complete marker becomes visible. An
                    // interrupted staging file cannot authorize any cleanup.
                    let stage = marker.with_extension(format!("stage-{}", std::process::id()));
                    synced(&stage, receipt.as_bytes())?;
                    std::fs::hard_link(&stage, &marker).map_err(|_| STORAGE)?;
                    std::fs::remove_file(stage).map_err(|_| STORAGE)?;
                }
                Some(original) if original == receipt => {}
                _ => return Err(STALE),
            }
            sync_parent(&marker)?;
            if resume {
                // Even after restore, delete only a subset of confirmed rows.
                if !records.matches(&statement["records"]) {
                    return Err(STALE);
                }
                records.clean(&mut tx, scope)?;
                tx.commit().map_err(|_| STORAGE)?;
            }
            Ok(
                json!({"receipt":receipt,"suppressed":true,"managed_cleanup":resume,
                "physical_purge":"pending","external_evidence_required":true,
                "unknown_horizons":rules.retention.values().filter(|v|v.physical_purge_by.is_none()).count()}),
            )
        }
    }
}
