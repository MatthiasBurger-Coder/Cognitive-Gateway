//! Read-only projection. The operator owns admission, pinning and independent review.
use crate::{observation::*, sessions::development::Assignment};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Finding {
    reviewer: u64,
    evidence: String,
}

/// Private attestation by the review owner. Never accept this from a client.
/// Evidence order: product impact, diagnosis, independent QA reproduction.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepairDecision {
    version: u8,
    client: Client,
    trace_sha256: String,
    case_ref: String,
    product: Finding,
    engineering: Finding,
    qa: Finding,
    hypotheses: [String; 2],
    counterevidence: String,
    regression: String,
    rca: String,
    repair: String,
    confirmed: bool,
    approved: bool,
}

fn valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        && value.bytes().any(|c| c != b'0')
}

fn case_id(assignment: &Assignment, client: Client, trace: &str) -> Option<String> {
    digest(&(
        "cg.case.v1",
        ObservationContext::binding(assignment, client)?,
        trace,
    ))
}

impl RepairDecision {
    /// SHA-256 of the dedicated regression step name pinned by the reviewer.
    pub fn regression(&self) -> &str {
        &self.regression
    }

    /// References only, never permission to apply or accept the repair.
    pub fn references(&self, assignment: &Assignment) -> Option<[String; 2]> {
        let reviewers = [
            self.product.reviewer,
            self.engineering.reviewer,
            self.qa.reviewer,
        ];
        let evidence = [
            &self.product.evidence,
            &self.engineering.evidence,
            &self.qa.evidence,
            &self.hypotheses[0],
            &self.hypotheses[1],
            &self.counterevidence,
            &self.regression,
            &self.rca,
            &self.repair,
        ];
        if self.version != 1
            || !self.confirmed
            || !self.approved
            || reviewers.contains(&0)
            || reviewers.into_iter().collect::<BTreeSet<_>>().len() != 3
            || evidence.iter().any(|s| !valid(s))
            || evidence.into_iter().collect::<BTreeSet<_>>().len() != evidence.len()
            || !valid(&self.trace_sha256)
            || self.case_ref != case_id(assignment, self.client, &self.trace_sha256)?
        {
            return None;
        }
        Some([self.case_ref.clone(), digest(self)?])
    }
}

pub const MAX_BYTES: usize = 1024 * 1024;
const MAX_EVENTS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    Denied,
    Invalid,
    Missing,
    Unresolved,
}

/// The adapter must recheck current admission and retention on every read.
pub trait ForensicPort {
    fn timeline(&self) -> Result<Timeline, Gap>;
}

#[derive(Debug, Serialize)]
pub struct Timeline {
    pub version: u8,
    pub case_ref: String,
    pub client: Client,
    pub requests: Vec<Request>,
    /// Sequence numbers from different requests have no common clock.
    pub clock_ambiguous: bool,
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub context: ObservationContext,
    pub events: Vec<Event>,
    pub first_failure: Option<u64>,
    pub incomplete: bool,
    pub conflict: bool,
    pub duplicate: bool,
}

impl Timeline {
    /// Check the review against a freshly authorized case, including the observed failure.
    pub fn decision(
        &self,
        assignment: &Assignment,
        review: &RepairDecision,
    ) -> Result<[String; 2], Gap> {
        let refs = review.references(assignment).ok_or(Gap::Unresolved)?;
        if refs[0] != self.case_ref
            || !self
                .requests
                .iter()
                .any(|r| r.first_failure.is_some() && !r.incomplete)
        {
            return Err(Gap::Unresolved);
        }
        Ok(refs)
    }
}

/// Input is an immutable snapshot pinned independently by the admitting host.
/// No attempt is made to order concurrent requests by their file offsets.
pub fn project(
    assignment: &Assignment,
    client: Client,
    expected_sha256: &str,
    bytes: &[u8],
) -> Result<Timeline, Gap> {
    use sha2::{Digest, Sha256};
    if bytes.is_empty() {
        return Err(Gap::Missing);
    }
    if bytes.len() > MAX_BYTES {
        return Err(Gap::Invalid);
    }
    if format!("{:x}", Sha256::digest(bytes)) != expected_sha256 {
        return Err(Gap::Denied);
    }
    let binding = ObservationContext::binding(assignment, client).ok_or(Gap::Denied)?;
    let mut groups = BTreeMap::<ObservationContext, Vec<Event>>::new();
    for (index, line) in std::str::from_utf8(bytes)
        .map_err(|_| Gap::Invalid)?
        .lines()
        .enumerate()
    {
        if index >= MAX_EVENTS || line.len() > 1024 {
            return Err(Gap::Invalid);
        }
        let e: Event = serde_json::from_str(line).map_err(|_| Gap::Invalid)?;
        if e.context.binding.as_ref() != Some(&binding)
            || u64::from(e.context.attempt) != assignment.attempt
        {
            return Err(Gap::Denied);
        }
        if [e.context.instance, e.context.request, e.sequence, e.span].contains(&0)
            || e.parent == Some(0)
            || e.parent == Some(e.span)
            || e.elapsed_us.is_some() != e.outcome.is_some()
            || (e.operation == Operation::Delivery) != e.parent.is_none()
        {
            return Err(Gap::Invalid);
        }
        groups.entry(e.context.clone()).or_default().push(e);
    }
    Ok(Timeline {
        version: 1,
        case_ref: case_id(assignment, client, expected_sha256).ok_or(Gap::Denied)?,
        client,
        clock_ambiguous: groups.len() > 1,
        requests: groups
            .into_iter()
            .map(|(context, events)| reconstruct(context, events))
            .collect(),
    })
}

fn reconstruct(context: ObservationContext, mut events: Vec<Event>) -> Request {
    events.sort_by_key(|e| e.sequence);
    let mut incomplete = false;
    let mut conflict = false;
    let mut duplicate = false;
    let mut first_failure = None;
    let mut starts = BTreeMap::new();
    let mut ends = BTreeSet::new();
    let mut previous = None;
    let mut roots = BTreeSet::new();
    for e in &events {
        if previous == Some(e) {
            duplicate = true;
            continue;
        }
        let last = previous.map_or(0, |p: &Event| p.sequence);
        conflict |= last == e.sequence;
        incomplete |= last.checked_add(1) != Some(e.sequence);
        previous = Some(e);
        if let Some(parent) = e.parent {
            incomplete |= !starts.contains_key(&parent);
            // Delivery may finish before a timed-out worker.
            conflict |= ends.contains(&parent) && !roots.contains(&parent);
        } else {
            roots.insert(e.span);
        }
        let identity = (e.operation, e.parent);
        match e.outcome {
            None => {
                conflict |= starts.insert(e.span, identity).is_some() || ends.contains(&e.span);
            }
            Some(outcome) => {
                conflict |= !ends.insert(e.span);
                if let Some(start) = starts.get(&e.span) {
                    conflict |= start != &identity
                } else {
                    incomplete = true
                }
                match outcome {
                    Outcome::Returned => {}
                    Outcome::Unknown => incomplete = true,
                    _ => {
                        first_failure.get_or_insert(e.sequence);
                    }
                }
            }
        }
    }
    incomplete |= roots.is_empty() || starts.keys().any(|s| !ends.contains(s));
    conflict |= roots.len() > 1;
    Request {
        context,
        events,
        first_failure,
        incomplete: incomplete || conflict,
        conflict,
        duplicate,
    }
}
