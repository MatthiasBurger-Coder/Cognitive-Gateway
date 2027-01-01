//! Host-owned solver health. Nothing in this module accepts client claims or dispatches work.
use super::qualify;
use gateway_domain::{
    ContentDigest, ReferenceId, context_content_digest,
    invocation_qualification::{
        QualificationMeasurements, QualificationProfile, QualificationProvenance, QualificationRole,
    },
};
use serde::Serialize;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum Runner {
    Local {
        artifact: ContentDigest,
        variant: ReferenceId,
    },
    Cli {
        executable: ContentDigest,
        version: ReferenceId,
        provider: ReferenceId,
        model: ReferenceId,
        authenticated_identity: ContentDigest,
    },
}

/// Provenance includes the scoped model, tokenizer, runtime, renderer and hardware pins.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Identity {
    pub profile: ContentDigest,
    pub candidate: ReferenceId,
    pub provenance: QualificationProvenance,
    pub runner: Runner,
    pub context_tokens: u32,
    pub concurrency: u16,
    pub workload: ContentDigest,
    pub device: Option<ReferenceId>,
}

/// Peak additional bytes above the measured residency baseline, including the
/// full combined context and all concurrent requests. Never add weights twice.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GpuPeak {
    pub baseline: ContentDigest,
    pub resident: u64,
    pub additional: u64,
    pub reserve: u64,
}

/// Read while the host holds the resource reservation. No cached free-space values.
pub struct Capacity {
    pub baseline: ContentDigest,
    pub available: u64,
    pub observed_at: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    IdentityDrift,
    Unhealthy,
    Revoked,
    ClockRegression,
    Expired,
    MissingCapacity,
    StaleCapacity,
    InsufficientCapacity,
    WrongRole,
    Unqualified,
    Ambiguous,
}

/// The trusted adapter must resolve aliases and check authentication, locality,
/// revocation and health before yielding a single observed identity.
pub struct Observation {
    pub identity: Identity,
    pub capacity: Option<Capacity>,
}

/// One immutable qualification per candidate. A failed check is sticky for
/// this instance. Only a new measured probe can produce another instance.
pub struct Qualified {
    identity: Identity,
    peak: Option<GpuPeak>,
    receipt: ContentDigest,
    last_checked: u64,
    expires_at: u64,
    quarantine: Option<Reason>,
}

impl Qualified {
    pub fn from_probe(
        expected: Identity,
        profile: &QualificationProfile,
        measured: &QualificationMeasurements,
        peak: Option<GpuPeak>,
        issued_at: u64,
        binding_expires: u64,
        observed: Result<Observation, Reason>,
    ) -> Result<Self, Reason> {
        if profile.role != QualificationRole::ToolProposal {
            return Err(Reason::WrongRole);
        }
        let p = &expected.provenance;
        if p != &profile.provenance
            || expected.workload != measured.cases_digest
            || [&p.model, &p.tokenizer, &p.runtime, &p.renderer, &p.dataset]
                .iter()
                .any(|pin| pin.scope != profile.id.scope)
            || expected.context_tokens == 0
            || expected.concurrency == 0
            || profile.gpu_used != expected.device.is_some()
            || profile.gpu_used != peak.is_some()
        {
            return Err(Reason::IdentityDrift);
        }
        let decision = qualify(profile, measured);
        if !decision.eligible_for_promotion {
            return Err(Reason::Unqualified);
        }
        if let Some(peak) = &peak {
            use gateway_domain::invocation_qualification::QualificationMetric::VramBytes;
            if measured
                .metrics
                .get(&VramBytes)
                .is_none_or(|m| m.numerator.checked_sub(peak.resident) != Some(peak.additional))
            {
                return Err(Reason::IdentityDrift);
            }
        }
        let expires_at = binding_expires.min(issued_at.saturating_add(86400));
        let receipt = context_content_digest(
            &serde_json::to_vec(&(
                "solver-qualification/v1",
                &expected,
                &decision,
                &peak,
                issued_at,
                expires_at,
            ))
            .expect("qualification receipt"),
        );
        let mut result = Self {
            identity: expected,
            peak,
            receipt,
            last_checked: issued_at,
            expires_at,
            quarantine: None,
        };
        result.recheck(issued_at, observed)?;
        Ok(result)
    }

    pub fn receipt(&self) -> &ContentDigest {
        &self.receipt
    }
    pub fn quarantine(&self) -> Option<Reason> {
        self.quarantine
    }
    pub fn expires_at(&self) -> u64 {
        self.expires_at
    }

    pub fn recheck(
        &mut self,
        now: u64,
        observed: Result<Observation, Reason>,
    ) -> Result<&Identity, Reason> {
        if let Some(reason) = self.quarantine {
            return Err(reason);
        }
        if let Err(reason) = self.check(now, observed) {
            self.quarantine = Some(reason);
            return Err(reason);
        }
        self.last_checked = now;
        Ok(&self.identity)
    }

    fn check(&self, now: u64, observed: Result<Observation, Reason>) -> Result<(), Reason> {
        if now < self.last_checked {
            return Err(Reason::ClockRegression);
        }
        if now >= self.expires_at {
            return Err(Reason::Expired);
        }
        let observation = observed?;
        if observation.identity != self.identity {
            return Err(Reason::IdentityDrift);
        }
        match (&self.peak, observation.capacity) {
            (None, None) => Ok(()),
            (Some(peak), Some(current)) => {
                if current.observed_at != now {
                    return Err(Reason::StaleCapacity);
                }
                if current.baseline != peak.baseline {
                    return Err(Reason::IdentityDrift);
                }
                if peak
                    .additional
                    .checked_add(peak.reserve)
                    .is_none_or(|bytes| bytes > current.available)
                {
                    return Err(Reason::InsufficientCapacity);
                }
                Ok(())
            }
            _ => Err(Reason::MissingCapacity),
        }
    }
}

/// A session host publishes one frozen set per scoped profile. Replacements
/// require a new set of qualified bindings. Restart requires fresh probes.
pub struct Registry {
    entries: std::collections::BTreeMap<ReferenceId, Qualified>,
}

impl Registry {
    pub fn publish(
        scope: &gateway_domain::ContextScopeId,
        profile: &ContentDigest,
        bindings: impl IntoIterator<Item = Qualified>,
    ) -> Result<Self, Reason> {
        let mut entries = std::collections::BTreeMap::new();
        for binding in bindings {
            if let Some(reason) = binding.quarantine() {
                return Err(reason);
            }
            if &binding.identity.provenance.model.scope != scope
                || &binding.identity.profile != profile
            {
                return Err(Reason::IdentityDrift);
            }
            let candidate = binding.identity.candidate.clone();
            if entries.insert(candidate, binding).is_some() {
                return Err(Reason::Ambiguous);
            }
        }
        if entries.is_empty() {
            return Err(Reason::Unqualified);
        }
        Ok(Self { entries })
    }

    pub fn status(&self, candidate: &ReferenceId) -> Option<&Qualified> {
        self.entries.get(candidate)
    }

    pub fn recheck(
        &mut self,
        candidate: &ReferenceId,
        now: u64,
        observed: Result<Observation, Reason>,
    ) -> Result<&Identity, Reason> {
        self.entries
            .get_mut(candidate)
            .ok_or(Reason::Unqualified)?
            .recheck(now, observed)
    }
}
