//! Pinned, signed development lesson dependencies. No positive result outlives
//! this inspection. The root and every parent use the same admitted service.
use super::*;
use gateway_domain::memory::MemoryEligibilityReference;

#[derive(Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dependency {
    session: SessionId,
    pub(super) lesson: ReferenceId,
    pin: MemoryEligibilityReference,
}

const MAX_EDGES: usize = 8;

// Charge each edge, including repeated references. Only identical shared
// ancestors may reuse a completed check in this traversal.
fn visit<'a>(
    children: &'a [Dependency],
    active: &mut Vec<&'a SessionId>,
    checked: &mut Vec<&'a Dependency>,
    budget: &mut usize,
    load: &impl Fn(&Dependency) -> Result<&'a [Dependency]>,
) -> Result<()> {
    *budget = budget
        .checked_sub(children.len())
        .ok_or(SessionError::LimitExceeded)?;
    for child in children {
        if active.contains(&&child.session) {
            return Err(SessionError::StaleRevision);
        }
        if checked.contains(&child) {
            continue;
        }
        active.push(&child.session);
        visit(load(child)?, active, checked, budget, load)?;
        active.pop();
        checked.push(child);
    }
    Ok(())
}

impl Service<'_> {
    pub(super) fn lesson_reference(&self, c: &Candidate, s: &Statement) -> Result<Dependency> {
        let r = &c.entry.record;
        let pin = self
            .memory
            .eligibility_reference(&r.scope, &r.id, self.current()?)
            .map_err(memory_error)?;
        if pin.revision != c.entry.revision
            || pin.eligibility_version != c.entry.eligibility_version
        {
            return Err(SessionError::StaleRevision);
        }
        Ok(Dependency {
            session: c.session.clone(),
            lesson: ReferenceId::new(format!("lesson-{}", digest(&json!(s))))
                .map_err(invalid_input)?,
            pin,
        })
    }

    pub(super) fn check_support(&self, c: &Candidate, s: &Statement) -> Result<()> {
        if !s.depends_on.is_empty() {
            let entries = self
                .memory
                .store()
                .list(&c.entry.record.scope)
                .map_err(memory_error)?;
            self.supported(c, s, &entries)?;
        }
        Ok(())
    }

    pub(super) fn supported(
        &self,
        c: &Candidate,
        s: &Statement,
        entries: &[MemoryEntry],
    ) -> Result<()> {
        if s.depends_on.is_empty() {
            return Ok(());
        }
        let mut checked = Vec::new();
        let mut budget = MAX_EDGES;
        visit(
            &s.depends_on,
            &mut vec![&c.session],
            &mut checked,
            &mut budget,
            &|dependency| {
                if dependency.pin.scope != c.entry.record.scope {
                    return Err(SessionError::ScopeDenied);
                }
                let parent = self.candidate(&dependency.session)?;
                if !entries.contains(&parent.entry) || parent.entry.record.id != dependency.pin.id {
                    return Err(SessionError::StaleRevision);
                }
                let approval = self.approved(&parent)?;
                if approval.lesson.is_none()
                    || self.lesson_reference(&parent, approval)? != *dependency
                {
                    return Err(SessionError::StaleRevision);
                }
                let (conflicts, ambiguous) = self.conflicts(&parent, approval, entries)?;
                if !conflicts.is_empty()
                    || ambiguous
                    || !self.registered(&parent, self.fresh(&parent, approval)?.0)?
                {
                    return Err(SessionError::AuthorityDenied);
                }
                Ok(&approval.depends_on)
            },
        )?;

        // Independent source checks can take time. Recheck all generations
        // and the exclusive expiry boundary before disclosing the child.
        let at = self.current()?;
        for parent in checked {
            if !entries
                .iter()
                .any(|e| e.record.id == parent.pin.id && at < e.record.expires_at)
                || !self
                    .memory
                    .revalidate_reference(&parent.pin, at)
                    .map_err(memory_error)?
            {
                return Err(SessionError::StaleRevision);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn node(session: &str) -> Dependency {
        serde_json::from_value(json!({
            "session": session, "lesson":"lesson-id", "pin":{
                "schema_version":1,"scope":"scope","id":format!("experience-{session}"),
                "revision":2,"eligibility_version":2,"source_snapshot":"snapshot",
                "source_digest":"a".repeat(64)
            }
        }))
        .unwrap()
    }

    #[test]
    fn bounded_dependencies_fail_closed_on_cycles_and_reuse_only_identical_pins() {
        let root = node("root");
        let parent = [node("parent")];
        let back = [root.clone()];
        let mut budget = MAX_EDGES;
        assert_eq!(
            visit(
                &parent,
                &mut vec![&root.session],
                &mut vec![],
                &mut budget,
                &|_| Ok(&back)
            ),
            Err(SessionError::StaleRevision)
        );
        let mut budget = MAX_EDGES;
        assert_eq!(
            visit(
                &vec![root.clone(); MAX_EDGES + 1],
                &mut vec![],
                &mut vec![],
                &mut budget,
                &|_| panic!("over budget")
            ),
            Err(SessionError::LimitExceeded)
        );
        let mut changed = root.clone();
        changed.pin.eligibility_version += 1;
        let calls = Cell::new(0);
        let mut budget = MAX_EDGES;
        visit(
            &[root.clone(), root, changed],
            &mut vec![],
            &mut vec![],
            &mut budget,
            &|_| {
                calls.set(calls.get() + 1);
                Ok(&[])
            },
        )
        .unwrap();
        assert_eq!(calls.get(), 2);
    }
}
