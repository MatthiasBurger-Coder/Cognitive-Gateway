//! Operator-only capture from a fresh, locked development receipt.
use super::{
    binding_owner, definition_json, error, experience::VerifiedOutcome, invalid_input, read,
};
use crate::{codex_workspace::LocalWorkspaceResolver, postgres_memory::PostgresMemoryStore};
use gateway_application::{
    codex::{WorkspaceReference, WorkspaceResolver},
    memory::MemoryApplication,
    sessions::{
        SessionError, content_reference,
        development::{Outcome, Receipt},
    },
};
use std::path::Path;

pub(crate) struct Capture<'a> {
    pub admission: &'a Path,
    pub workspace: &'a Path,
    pub database: &'a str,
}

impl Capture<'_> {
    pub(crate) fn retention(
        &self,
        task: &gateway_application::sessions::development::Assignment,
    ) -> Result<u32, SessionError> {
        self.admit(task).map(|(seconds, _)| seconds)
    }

    fn admit(
        &self,
        task: &gateway_application::sessions::development::Assignment,
    ) -> Result<(u32, std::fs::File), SessionError> {
        let path = |p: &Path| {
            if !p.is_absolute() {
                return Err(SessionError::InvalidInput);
            }
            p.to_str()
                .map(str::to_owned)
                .ok_or(SessionError::InvalidInput)
        };
        let definition = read(&path(self.admission)?, 1_048_575)?;
        definition_json::parse(&definition)?;
        let resolver = LocalWorkspaceResolver::from_json(&definition).map_err(error)?;
        let binding = resolver
            .resolve(&WorkspaceReference {
                working_directory: path(self.workspace)?,
                repository: path(self.workspace)?,
            })
            .map_err(error)?;
        if binding.canonical_scope != task.scope || binding_owner(&binding)? != task.owner {
            return Err(SessionError::ScopeDenied);
        }
        let config = resolver
            .host(&binding)
            .map_err(error)?
            .sessions
            .filter(|s| s.enabled && s.issuers.contains(&task.owner.principal))
            .ok_or(SessionError::AuthorityDenied)?;
        let retention = config
            .experience_retention_seconds
            .filter(|v| *v > 0)
            .ok_or(SessionError::UnsupportedCapability)?;
        if read(&path(&config.store_file)?, 4096)?.trim() != self.database.trim() {
            return Err(SessionError::ScopeDenied);
        }
        let guard = super::erasure::guard(&config.store_file, task.scope.as_str(), &task.owner)?;
        Ok((retention, guard))
    }

    pub(crate) fn record(
        &self,
        receipt: &Receipt,
        observed: i64,
        now: impl FnOnce() -> Result<i64, SessionError>,
    ) -> Result<(), SessionError> {
        if receipt.outcome() != Outcome::Verified {
            return Err(SessionError::InvalidState);
        }
        let task = receipt.assignment();
        let (retention, _guard) = self.admit(task)?;
        let evidence = content_reference(
            &format!("development-v1-{}", receipt.key()),
            &serde_json::to_vec(receipt).map_err(invalid_input)?,
        )?;
        // The journal guard holds a connection. Use a separate pool even when
        // the verifier is configured with a single checkout per pool.
        let store = PostgresMemoryStore::for_capture(self.database)
            .map_err(|_| SessionError::StorageUnavailable)?;
        VerifiedOutcome {
            scope: &task.scope,
            run: &task.run,
            evidence: &evidence,
            validation: "independent-development-verification",
            label: "verified-development-checks",
            observed,
            retention,
        }
        .record(&mut MemoryApplication::new(store), now()?, false)?;
        Ok(())
    }
}
