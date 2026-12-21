use super::*;
use hmac::{Hmac, KeyInit, Mac};
use sha2_mac::Sha256;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GrantState {
    Granted,
    Denied,
    Withdrawn,
}

/// Untrusted persistence data. Never use as authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentEvidence {
    pub version: u8,
    pub reference: ConsentRecordRef,
    pub binding: ActionBinding,
    pub issuer: PrincipalId,
    pub status: GrantState,
    pub tag: [u8; 32],
}

impl ConsentEvidence {
    pub fn record(&self) -> &ConsentRecordRef {
        &self.reference
    }
    pub fn binding(&self) -> &ActionBinding {
        &self.binding
    }
    pub fn issuer(&self) -> &PrincipalId {
        &self.issuer
    }

    pub(in crate::sessions) fn reload(
        &self,
        host: &dyn InteractionAuthorityPort,
    ) -> Result<VerifiedConsent, SessionError> {
        let grant = self.require_live(host.load_consent(&self.binding.owner, self.record())?)?;
        self.require_live(host.live_status(&grant)?)
    }

    pub fn require_live(&self, status: ConsentStatus) -> Result<VerifiedConsent, SessionError> {
        match status {
            ConsentStatus::Granted(current) if current.evidence() == self => Ok(*current),
            _ => Err(SessionError::AuthorityDenied),
        }
    }
}

/// One authority per trusted store scope. Never obtain a key from a record.
pub struct ConsentAuthority([u8; 32]);

impl ConsentAuthority {
    pub fn new(key: [u8; 32]) -> Self {
        Self(key)
    }

    fn reference(
        binding: &ActionBinding,
        issuer: &PrincipalId,
    ) -> Result<ConsentRecordRef, SessionError> {
        let bytes = serde_json::to_vec(&("cg.consent-record/2.0", binding, issuer))
            .map_err(|_| SessionError::InvalidInput)?;
        content_reference(&format!("grant-{}", binding.pending.as_str()), &bytes)
            .map(ConsentRecordRef)
    }

    fn mac(&self, row: &ConsentEvidence) -> Result<Hmac<Sha256>, SessionError> {
        if row.version != 1
            || row.issuer != row.binding.owner.principal
            || row.binding.issued_revision.value() == 0
            || !(1..=MAX_REVISION).contains(&row.binding.expires_at_ms)
        {
            return Err(SessionError::AuthorityDenied);
        }
        let bytes = serde_json::to_vec(&(
            "cg.consent-decision",
            row.version,
            &row.reference,
            &row.binding,
            &row.issuer,
            row.status,
        ))
        .map_err(|_| SessionError::InvalidInput)?;
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.0).map_err(|_| SessionError::AuthorityDenied)?;
        mac.update(&bytes);
        Ok(mac)
    }

    pub fn sign(
        &self,
        binding: ActionBinding,
        issuer: PrincipalId,
        status: GrantState,
    ) -> Result<ConsentEvidence, SessionError> {
        let reference = Self::reference(&binding, &issuer)?;
        let mut row = ConsentEvidence {
            version: 1,
            reference,
            binding,
            issuer,
            status,
            tag: [0; 32],
        };
        row.tag = self.mac(&row)?.finalize().into_bytes().into();
        Ok(row)
    }

    pub fn authenticate(&self, row: &ConsentEvidence) -> Result<(), SessionError> {
        if row.reference != Self::reference(&row.binding, &row.issuer)? {
            return Err(SessionError::AuthorityDenied);
        }
        self.mac(row)?
            .verify_slice(&row.tag)
            .map_err(|_| SessionError::AuthorityDenied)
    }

    pub fn verify(
        &self,
        row: &ConsentEvidence,
        owner: &OwnerBinding,
        expected: &ActionBinding,
        now_ms: u64,
    ) -> Result<VerifiedConsent, SessionError> {
        self.authenticate(row)?;
        if row.status != GrantState::Granted || owner != &expected.owner || &row.binding != expected
        {
            return Err(SessionError::AuthorityDenied);
        }
        if now_ms >= expected.expires_at_ms {
            return Err(SessionError::ExpiredInteraction);
        }
        Ok(VerifiedConsent(row.clone()))
    }
}

/// A live decision for one authority. Always compare to that authority at use.
///
/// ```compile_fail
/// use gateway_application::sessions::VerifiedConsent;
/// let _ = VerifiedConsent::from_trusted_record;
/// ```
/// ```compile_fail
/// use gateway_application::sessions::{VerifiedConsent, ConsentEvidence};
/// fn forge(row: ConsentEvidence) -> VerifiedConsent { VerifiedConsent(row) }
/// ```
/// ```compile_fail
/// use gateway_application::sessions::VerifiedConsent;
/// let _: VerifiedConsent = serde_json::from_str("{}").unwrap();
/// ```
/// ```compile_fail
/// use gateway_application::sessions::VerifiedConsent;
/// let _ = VerifiedConsent::default();
/// ```
/// ```compile_fail
/// use gateway_application::sessions::{VerifiedConsent, ConsentEvidence};
/// fn forge(row: ConsentEvidence) -> VerifiedConsent { row.into() }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedConsent(ConsentEvidence);

impl VerifiedConsent {
    pub fn evidence(&self) -> &ConsentEvidence {
        &self.0
    }
    pub fn record(&self) -> &ConsentRecordRef {
        self.0.record()
    }
    pub fn issuer(&self) -> &PrincipalId {
        self.0.issuer()
    }
    pub fn binding(&self) -> &ActionBinding {
        self.0.binding()
    }
    pub fn check_approval(
        &self,
        current: &ActionBinding,
        revision: Revision,
        now_ms: u64,
        revoked: bool,
    ) -> Result<(), SessionError> {
        if revoked {
            return Err(SessionError::AuthorityDenied);
        }
        if now_ms >= self.0.binding.expires_at_ms {
            return Err(SessionError::ExpiredInteraction);
        }
        if &self.0.binding != current || revision != current.issued_revision {
            return Err(SessionError::InvalidInteraction);
        }
        Ok(())
    }
    /// Approval advances the session revision; it never rewrites the issuance
    /// revision inside the grant. Live revocation and current basis still apply.
    pub fn check_dispatch(
        &self,
        current: &ActionBinding,
        accepted_revision: Revision,
        now_ms: u64,
        revoked: bool,
    ) -> Result<(), SessionError> {
        self.check_approval(current, current.issued_revision, now_ms, revoked)?;
        if accepted_revision != current.issued_revision.next()? {
            return Err(SessionError::StaleRevision);
        }
        Ok(())
    }
}
