//! Detached origin evidence. The host chooses the domain and keys out of band.
use super::{ConnectorManifest, canonical, identifier};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const VERSION: u8 = 1;
const MAX_PROOF_BYTES: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidEvidence;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    version: u8,
    key_id: String,
    identity: String,
    tag: [u8; 32],
}

/// First key signs. Remaining keys are accepted only for verification.
/// Deliberately neither serializable nor Debug.
pub struct ManifestAuthority<'a> {
    domain: &'a str,
    keys: &'a [(&'a str, &'a [u8; 32])],
}

impl<'a> ManifestAuthority<'a> {
    pub fn new(
        domain: &'a str,
        keys: &'a [(&'a str, &'a [u8; 32])],
    ) -> Result<Self, InvalidEvidence> {
        if !identifier(domain) || !(1..=8).contains(&keys.len()) {
            return Err(InvalidEvidence);
        }
        for (i, (id, _)) in keys.iter().enumerate() {
            if !identifier(id) || keys[..i].iter().any(|(other, _)| other == id) {
                return Err(InvalidEvidence);
            }
        }
        Ok(Self { domain, keys })
    }

    pub fn identity(&self, manifest: &ConnectorManifest) -> String {
        let bytes = canonical(&(
            "cg.manifest.identity",
            VERSION,
            self.domain,
            manifest.definition(),
        ));
        format!("{:x}", Sha256::digest(bytes))
    }

    fn mac(&self, key: &[u8; 32], id: &str, identity: &str) -> Hmac<sha2_mac::Sha256> {
        let mut mac = Hmac::new_from_slice(key).expect("HMAC accepts 32-byte keys");
        mac.update(&canonical(&(
            "cg.manifest.hmac",
            VERSION,
            self.domain,
            id,
            identity,
        )));
        mac
    }

    /// Issue only after independent host validation of the source.
    pub fn attest(&self, manifest: &ConnectorManifest) -> Vec<u8> {
        let (id, key) = self.keys[0];
        let identity = self.identity(manifest);
        let tag = self.mac(key, id, &identity).finalize().into_bytes().into();
        canonical(&Proof {
            version: VERSION,
            key_id: id.into(),
            identity,
            tag,
        })
    }

    /// No fallback to a bare digest. The caller still enforces revision and policy.
    pub fn verify(
        &self,
        envelope: &[u8],
        proof: &[u8],
    ) -> Result<ConnectorManifest, InvalidEvidence> {
        // Serde structs also accept positional arrays. Require the named wire object.
        if proof.len() > MAX_PROOF_BYTES || !proof.trim_ascii_start().starts_with(b"{") {
            return Err(InvalidEvidence);
        }
        let proof: Proof = serde_json::from_slice(proof).map_err(|_| InvalidEvidence)?;
        if proof.version != VERSION {
            return Err(InvalidEvidence);
        }
        let &(id, key) = self
            .keys
            .iter()
            .find(|(id, _)| *id == proof.key_id)
            .ok_or(InvalidEvidence)?;
        let manifest = ConnectorManifest::from_json(envelope).map_err(|_| InvalidEvidence)?;
        let identity = self.identity(&manifest);
        if proof.identity != identity {
            return Err(InvalidEvidence);
        }
        self.mac(key, id, &identity)
            .verify_slice(&proof.tag)
            .map_err(|_| InvalidEvidence)?;
        Ok(manifest)
    }
}
