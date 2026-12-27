//! Dedicated operator input. The private file is the admission boundary.
use super::*;
use crate::{cognitive_store::CognitiveStore, session_store::PostgresSessionStore, trusted_file};
use serde::Deserialize;
use std::{io::Read, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    database: String,
    account: u64,
    token: String,
    git: PathBuf,
    curl: PathBuf,
    checkout: PathBuf,
    workspace: PathBuf,
    assignment: Assignment,
}

impl Profile {
    fn verify(self) -> Result<Receipt> {
        self.assignment.validate()?;
        if self.account != self.assignment.verifier_account
            || !self.checkout.is_absolute()
            || !self.workspace.is_absolute()
            || !self.git.is_absolute()
            || self
                .checkout
                .canonicalize()
                .map_err(|_| SessionError::Unavailable)?
                == self
                    .workspace
                    .canonicalize()
                    .map_err(|_| SessionError::Unavailable)?
        {
            return Err(SessionError::AuthorityDenied);
        }
        let source = IndependentVerifier {
            account: self.account,
            checkout: Checkout {
                root: self.checkout,
                git: self.git.clone(),
            },
            workspace: Checkout {
                root: self.workspace,
                git: self.git,
            },
            github: CurlReader::new(self.curl, Some(self.token))
                .map_err(|_| SessionError::InvalidInput)?,
        };
        let store = CognitiveStore::connect(&self.database, self.assignment.scope.clone())?;
        PostgresSessionStore::new(store)?.verify_development(&self.assignment, &source)
    }
}

/// No stdin, repository settings, environment overrides or client-supplied results.
pub fn verify_profile(path: &Path) -> Result<Receipt> {
    const LIMIT: u64 = 1_048_576;
    if !path.is_absolute() {
        return Err(SessionError::InvalidInput);
    }
    let file = trusted_file::open(path, trusted_file::Policy::Private)
        .map_err(|_| SessionError::AuthorityDenied)?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SessionError::Unavailable)?;
    if bytes.len() as u64 > LIMIT {
        return Err(SessionError::LimitExceeded);
    }
    let profile: Profile =
        serde_json::from_slice(&bytes).map_err(|_| SessionError::InvalidInput)?;
    profile.verify()
}
