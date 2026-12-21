//! Transactional, scoped cognitive journals. Database credentials belong only to
//! the trusted coordinator; workers/models never receive this adapter.
use gateway_domain::ContextScopeId;
use postgres::{Client, NoTls};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
pub struct CognitiveStore {
    client: Arc<Mutex<Client>>,
    scope: ContextScopeId,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Storage,
    InvalidJournal,
    Limit,
    CommitUnknown,
}
impl CognitiveStore {
    pub fn connect(connection: &str, scope: ContextScopeId) -> Result<Self, StoreError> {
        let mut configuration = connection
            .parse::<postgres::Config>()
            .map_err(|_| StoreError::Storage)?;
        configuration
            .connect_timeout(Duration::from_secs(3))
            .tcp_user_timeout(Duration::from_secs(5));
        let mut client = configuration
            .connect(NoTls)
            .map_err(|_| StoreError::Storage)?;
        client
            .batch_execute("SET statement_timeout = '5s'; SET lock_timeout = '5s'")
            .map_err(|_| StoreError::Storage)?;
        client
            .batch_execute(
                "CREATE TABLE IF NOT EXISTS cg_cognitive_journals (
            scope TEXT NOT NULL, kind TEXT NOT NULL,
            revision BIGINT NOT NULL CHECK (revision >= 0),
            payload TEXT NOT NULL CHECK (octet_length(payload) <= 33554432),
            digest TEXT NOT NULL, PRIMARY KEY(scope, kind))",
            )
            .map_err(|_| StoreError::Storage)?;
        Ok(Self {
            client: Arc::new(Mutex::new(client)),
            scope,
        })
    }
    pub(crate) fn consent_authority(
        &self,
    ) -> Result<gateway_application::sessions::ConsentAuthority, StoreError> {
        let mut client = self.client.lock().map_err(|_| StoreError::Storage)?;
        let mut tx = client.transaction().map_err(|_| StoreError::Storage)?;
        // Serialize first-time table creation across concurrent session hosts.
        tx.batch_execute(
            "SELECT pg_advisory_xact_lock(hashtext('cg_consent_keys'));
            CREATE TABLE IF NOT EXISTS cg_consent_keys (
                scope TEXT PRIMARY KEY, secret BYTEA NOT NULL CHECK (octet_length(secret) = 32))",
        )
        .map_err(|_| StoreError::Storage)?;
        // Keep the scope key outside the serialized journal and its digest.
        tx.execute(
            "INSERT INTO cg_consent_keys(scope, secret) VALUES ($1,
                uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid()))
             ON CONFLICT (scope) DO NOTHING",
            &[&self.scope.as_str()],
        )
        .map_err(|_| StoreError::Storage)?;
        let secret: Vec<u8> = tx
            .query_one(
                "SELECT secret FROM cg_consent_keys WHERE scope=$1",
                &[&self.scope.as_str()],
            )
            .map_err(|_| StoreError::Storage)?
            .try_get(0)
            .map_err(|_| StoreError::Storage)?;
        let key = secret.try_into().map_err(|_| StoreError::Storage)?;
        tx.commit().map_err(|_| StoreError::Storage)?;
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
        let mut client = self.client.lock().map_err(|_| StoreError::Storage)?;
        let mut tx = client.transaction().map_err(|_| StoreError::Storage)?;
        let row = tx
            .query_opt(
                "SELECT payload,digest FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR SHARE",
                &[&self.scope.as_str(), &kind],
            )
            .map_err(|_| StoreError::Storage)?;
        let verified = row.as_ref().map(verified_payload).transpose()?;
        let result = operation(verified)?;
        tx.commit().map_err(|_| StoreError::Storage)?;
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
        let raw = serde_json::to_string(initial).map_err(|_| StoreError::InvalidJournal)?;
        let hash = format!("{:x}", Sha256::digest(raw.as_bytes()));
        let mut client = self.client.lock().map_err(|_| StoreError::Storage)?;
        let mut tx = client.transaction().map_err(|_| StoreError::Storage)?;
        // A successful journal acknowledgement must survive a PostgreSQL
        // process restart even when the connection default is asynchronous.
        tx.batch_execute("SET LOCAL synchronous_commit = on")
            .map_err(|_| StoreError::Storage)?;
        tx.execute(
            "INSERT INTO cg_cognitive_journals VALUES ($1,$2,0,$3,$4) ON CONFLICT DO NOTHING",
            &[&self.scope.as_str(), &kind, &raw, &hash],
        )
        .map_err(|_| StoreError::Storage)?;
        let row = tx.query_one("SELECT payload,digest,revision FROM cg_cognitive_journals WHERE scope=$1 AND kind=$2 FOR UPDATE",
            &[&self.scope.as_str(), &kind]).map_err(|_| StoreError::Storage)?;
        let (payload, _) = verified_payload(&row)?;
        let revision: i64 = row.get(2);
        let mut state: T = serde_json::from_str(payload).map_err(|_| StoreError::InvalidJournal)?;
        let result = operation(&mut state)?;
        let next = serde_json::to_string(&state).map_err(|_| StoreError::InvalidJournal)?;
        if next.len() > 33_554_432 {
            return Err(StoreError::Limit.into());
        }
        if next != payload {
            let revision = revision.checked_add(1).ok_or(StoreError::Limit)?;
            let hash = format!("{:x}", Sha256::digest(next.as_bytes()));
            tx.execute("UPDATE cg_cognitive_journals SET payload=$3,digest=$4,revision=$5 WHERE scope=$1 AND kind=$2",
                &[&self.scope.as_str(), &kind, &next, &hash, &revision]).map_err(|_| StoreError::Storage)?;
        }
        tx.commit().map_err(|_| StoreError::CommitUnknown)?;
        Ok(result)
    }
}

fn verified_payload(row: &postgres::Row) -> Result<(&str, &str), StoreError> {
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
