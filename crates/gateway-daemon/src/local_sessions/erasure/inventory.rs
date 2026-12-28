//! Source projections and dependent copies owned by one exact binding.
use super::*;
use crate::cognitive_store::verified_payload;
use postgres::Transaction;
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct Inventory {
    pub data: BTreeMap<String, Value>,
    memory: Vec<String>,
    feedback: Vec<String>,
    files: Vec<PathBuf>,
    counts: BTreeMap<String, usize>,
}

impl Inventory {
    fn add(&mut self, adapter: &str, id: &str, value: Value) -> Result<()> {
        let key = digest(&json!([adapter, id]));
        if self
            .data
            .insert(key, json!({"adapter":adapter,"content":value}))
            .is_some()
        {
            return Err(STALE);
        }
        if self.data.len() > 2048 {
            return Err(SessionError::LimitExceeded);
        }
        *self.counts.entry(adapter.to_owned()).or_default() += 1;
        Ok(())
    }

    pub fn dependencies(&self) -> Vec<Value> {
        self.data.iter().filter(|(_, row)| row["adapter"]=="lesson").map(|(key,row)|{
            let content=&row["content"];
            json!({"lesson":key,"source":content["source"],"parents":content["review"]["parents"]})
        }).collect()
    }

    pub fn counts(&self) -> &BTreeMap<String, usize> {
        &self.counts
    }
    pub fn pins(&self) -> BTreeMap<&str, String> {
        self.data
            .iter()
            .map(|(key, value)| (key.as_str(), digest(value)))
            .collect()
    }
    pub fn matches(&self, pins: &Value) -> bool {
        self.pins().iter().all(|(key, value)| pins[*key] == **value)
    }

    pub fn clean(&self, tx: &mut Transaction<'_>, scope: &str) -> Result<()> {
        for id in &self.memory {
            let args: &[&(dyn postgres::types::ToSql + Sync)] = &[&scope, id];
            tx.execute(
                "DELETE FROM cg_verified_executions WHERE scope=$1 AND memory_id=$2",
                args,
            )
            .map_err(|_| STORAGE)?;
            if tx
                .execute(
                    "DELETE FROM cg_memory_entries WHERE scope=$1 AND id=$2",
                    args,
                )
                .map_err(|_| STORAGE)?
                != 1
            {
                return Err(STALE);
            }
        }
        // Journal DELETE is intentionally unavailable to the runtime role.
        let empty = feedback::tombstone()?;
        let hash = format!("{:x}", Sha256::digest(&empty));
        for kind in &self.feedback {
            let update = "UPDATE cg_cognitive_journals
                SET payload=$3,digest=$4,revision=revision+1
                WHERE scope=$1 AND kind=$2";
            let changed = tx
                .execute(update, &[&scope, kind, &empty, &hash])
                .map_err(|_| STORAGE)?;
            if changed != 1 {
                return Err(STALE);
            }
        }
        for path in &self.files {
            std::fs::remove_file(path).map_err(|_| STORAGE)?;
            sync_parent(path)?;
        }
        Ok(())
    }

    fn copies(&mut self, selector: &Path, target: &str) -> Result<()> {
        let prefix = format!(".cg-{target}-");
        for entry in std::fs::read_dir(selector.parent().ok_or(DENIED)?).map_err(|_| STORAGE)? {
            let path = entry.map_err(|_| STORAGE)?.path();
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(&prefix))
            else {
                continue;
            };
            let (kind, id) = name.split_once('-').ok_or(DENIED)?;
            if !matches!(
                kind,
                "cache" | "queue" | "export" | "publication" | "backup"
            ) || id.len() != 64
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || path == selector
            {
                return Err(DENIED);
            }
            let file = trusted_file::open(&path, Private).map_err(|_| STORAGE)?;
            let mut hash = Sha256::new();
            let bytes =
                std::io::copy(&mut file.take(67_108_865), &mut hash).map_err(|_| STORAGE)?;
            if bytes > 67_108_864 {
                return Err(SessionError::LimitExceeded);
            }
            self.add(kind, id, json!({"sha256":format!("{:x}",hash.finalize())}))?;
            if kind != "backup" {
                self.files.push(path)
            }
        }
        Ok(())
    }
}

pub(super) fn collect(
    tx: &mut Transaction<'_>,
    scope: &str,
    owner: &OwnerBinding,
    policy: &curation::Policy,
    selector: &Path,
) -> Result<Inventory> {
    let mut records = Inventory::default();
    // A partial restore with orphaned rows cannot be acknowledged as clean.
    let query = "SELECT EXISTS (
        SELECT 1 FROM cg_memory_entries m WHERE m.scope=$1 AND m.source_snapshot LIKE 'development-v1-%'
         AND NOT EXISTS (SELECT 1 FROM cg_cognitive_journals j WHERE j.scope=m.scope AND j.kind=m.source_snapshot)
        UNION ALL
        SELECT 1 FROM cg_verified_executions x WHERE x.scope=$1 AND x.trace LIKE 'development-v1-%'
         AND NOT EXISTS (SELECT 1 FROM cg_memory_entries m WHERE m.scope=x.scope AND m.id=x.memory_id AND m.source_snapshot=x.trace)
    )";
    let orphan: bool = tx.query_one(query, &[&scope]).map_err(|_| STORAGE)?.get(0);
    if orphan {
        return Err(STALE);
    }
    let rows = tx
        .query(
            "SELECT j.payload,j.digest,m.id,m.source_snapshot,row_to_json(m)::text,
         row_to_json(x)::text,x.trace FROM cg_memory_entries m
         JOIN cg_cognitive_journals j ON j.scope=m.scope AND j.kind=m.source_snapshot
         LEFT JOIN cg_verified_executions x ON x.scope=m.scope AND x.memory_id=m.id
         WHERE m.scope=$1 AND m.source_snapshot LIKE 'development-v1-%' LIMIT 2049",
            &[&scope],
        )
        .map_err(|_| STORAGE)?;
    if rows.len() > 2048 {
        return Err(SessionError::LimitExceeded);
    }
    for row in rows {
        let journal: Value =
            serde_json::from_str(verified_payload(&row)?.0).map_err(invalid_input)?;
        let receipt: development::Receipt =
            serde_json::from_value(journal["receipt"].clone()).map_err(invalid_input)?;
        let task = receipt.assignment();
        if &task.owner != owner {
            continue;
        }
        let id: &str = row.get(2);
        let source: &str = row.get(3);
        if task.scope.as_str() != scope
            || id != format!("experience-{}", task.run.as_str())
            || source != format!("development-v1-{}", task.key()?)
            || receipt.key() != task.key()?
        {
            return Err(STALE);
        }
        records.add(
            "source",
            id,
            json!({"receipt":receipt,"memory":row.get::<_,&str>(4)}),
        )?;
        if let Some(index) = row.get::<_, Option<&str>>(5) {
            if row.get::<_, &str>(6) != source {
                return Err(STALE);
            }
            records.add("index", id, json!(index))?;
        }
        for lesson in policy.lessons(owner, scope, id) {
            let pin = digest(&json!([id, lesson]));
            if !records.data.contains_key(&digest(&json!(["lesson", pin]))) {
                records.add(
                    "lesson",
                    &pin,
                    json!({"source":digest(&json!(["source",id])),"review":lesson}),
                )?;
            }
        }
        records.memory.push(id.to_owned());
    }
    for kind in feedback::kinds(owner) {
        if let Some(row) = tx
            .query_opt(
                "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2",
                &[&scope, &kind],
            )
            .map_err(|_| STORAGE)?
        {
            let raw = verified_payload(&row)?.0;
            if raw != feedback::tombstone()? {
                let value: Value = serde_json::from_str(raw).map_err(invalid_input)?;
                records.add("feedback", &kind, value)?;
                records.feedback.push(kind);
            }
        }
    }
    records.copies(selector, &identity(scope, owner))?;
    Ok(records)
}
