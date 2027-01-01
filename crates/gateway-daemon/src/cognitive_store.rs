//! Transactional, scoped cognitive journals. Database credentials belong only to
//! the trusted coordinator; workers/models never receive this adapter.
use crate::database::Database;
use gateway_domain::ContextScopeId;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct CognitiveStore {
    pub(crate) pool: Database,
    scope: ContextScopeId,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Storage,
    InvalidJournal,
    Limit,
    CommitUnknown,
}
fn storage_error<E>(_: E) -> StoreError {
    StoreError::Storage
}

impl CognitiveStore {
    pub fn connect(connection: &str, scope: ContextScopeId) -> Result<Self, StoreError> {
        let pool = Database::parse(connection).map_err(storage_error)?;
        pool.get().map_err(storage_error)?;
        Ok(Self { pool, scope })
    }
    pub(crate) fn consent_authority(
        &self,
    ) -> Result<gateway_application::sessions::ConsentAuthority, StoreError> {
        let mut client = self.pool.get().map_err(storage_error)?;
        let mut tx = client.transaction().map_err(storage_error)?;
        // Keep the scope key outside the serialized journal and its digest.
        tx.execute(
            "INSERT INTO cg_consent_keys(scope, secret) VALUES ($1,
                uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid()))
             ON CONFLICT (scope) DO NOTHING",
            &[&self.scope.as_str()],
        )
        .map_err(storage_error)?;
        let secret: Vec<u8> = tx
            .query_one(
                "SELECT secret FROM cg_consent_keys WHERE scope=$1",
                &[&self.scope.as_str()],
            )
            .map_err(storage_error)?
            .try_get(0)
            .map_err(storage_error)?;
        let key = secret.try_into().map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        Ok(gateway_application::sessions::ConsentAuthority::new(key))
    }
    pub fn scope(&self) -> &ContextScopeId {
        &self.scope
    }
    /// Authenticate the current committed row while holding a shared lock.
    pub(crate) fn inspect<R, E>(
        &self,
        kind: &str,
        operation: impl FnOnce(Option<(&str, &str)>) -> Result<R, E>,
    ) -> Result<R, E>
    where
        E: From<StoreError>,
    {
        let mut client = self.pool.get().map_err(storage_error)?;
        let mut tx = client.transaction().map_err(storage_error)?;
        let row = tx
            .query_opt(
                "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
                &[&self.scope.as_str(), &kind],
            )
            .map_err(storage_error)?;
        let verified = row.as_ref().map(verified_payload).transpose()?;
        let result = operation(verified)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
    /// Row lock serializes coordinators. Projection and routing change commit
    /// together. No cache is exposed before commit; a failed operation rolls back.
    pub fn transact<T, R, E>(
        &self,
        kind: &str,
        initial: &T,
        operation: impl FnOnce(&mut T) -> Result<R, E>,
    ) -> Result<R, E>
    where
        T: Serialize + DeserializeOwned,
        E: From<StoreError>,
    {
        self.transact_locked(kind, initial, |state, _, _| operation(state))
    }

    /// Additional journal rows must be written under the same scope lock and commit.
    pub(crate) fn transact_locked<T, R, E>(
        &self,
        kind: &str,
        initial: &T,
        operation: impl FnOnce(&mut T, &mut postgres::Transaction<'_>, usize) -> Result<R, E>,
    ) -> Result<R, E>
    where
        T: Serialize + DeserializeOwned,
        E: From<StoreError>,
    {
        let raw = serde_json::to_string(initial).map_err(|_| StoreError::InvalidJournal)?;
        let hash = format!("{:x}", Sha256::digest(raw.as_bytes()));
        let mut client = self.pool.get().map_err(storage_error)?;
        let mut tx = client.transaction().map_err(storage_error)?;
        // A successful journal acknowledgement must survive a PostgreSQL
        // process restart even when the connection default is asynchronous.
        tx.batch_execute("SET LOCAL synchronous_commit = on")
            .map_err(storage_error)?;
        tx.execute(
            "INSERT INTO cg_cognitive_journals VALUES ($1,$2,0,$3,$4) ON CONFLICT DO NOTHING",
            &[&self.scope.as_str(), &kind, &raw, &hash],
        )
        .map_err(storage_error)?;
        let row = tx.query_one("SELECT payload,digest,revision FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR UPDATE",
            &[&self.scope.as_str(), &kind]).map_err(storage_error)?;
        let (payload, _) = verified_payload(&row)?;
        let revision: i64 = row.get(2);
        let mut state: T = serde_json::from_str(payload).map_err(|_| StoreError::InvalidJournal)?;
        let result = operation(&mut state, &mut tx, payload.len())?;
        self.persist_locked(&mut tx, kind, payload, revision, &state)?;
        tx.commit().map_err(|_| StoreError::CommitUnknown)?;
        Ok(result)
    }

    /// The caller holds this journal row FOR UPDATE in the supplied transaction.
    pub(crate) fn persist_locked(
        &self,
        tx: &mut postgres::Transaction<'_>,
        kind: &str,
        payload: &str,
        revision: i64,
        state: &impl Serialize,
    ) -> Result<(), StoreError> {
        let next = serde_json::to_string(state).map_err(|_| StoreError::InvalidJournal)?;
        if next.len() > 33_554_432 {
            return Err(StoreError::Limit);
        }
        if next != payload {
            let revision = revision.checked_add(1).ok_or(StoreError::Limit)?;
            let hash = format!("{:x}", Sha256::digest(next.as_bytes()));
            tx.execute("UPDATE cg_cognitive_journals SET payload=$3,digest=$4,revision=$5 WHERE scope=$1 AND kind=$2",
                &[&self.scope.as_str(), &kind, &next, &hash, &revision]).map_err(storage_error)?;
        }
        Ok(())
    }
}

pub(crate) fn verified_payload(row: &postgres::Row) -> Result<(&str, &str), StoreError> {
    let payload: &str = row.get(0);
    let digest: &str = row.get(1);
    if digest != format!("{:x}", Sha256::digest(payload.as_bytes())) {
        return Err(StoreError::InvalidJournal);
    }
    Ok((payload, digest))
}

#[cfg(test)]
#[path = "cognitive_store_connection_tests.rs"]
mod connection_tests;
