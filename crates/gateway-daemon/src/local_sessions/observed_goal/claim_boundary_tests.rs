use super::*;

pub(in crate::local_sessions::observed_goal) fn reject_replay_allocation_and_relabelled_owner(
    mut claim: GoalClaim,
    allocation: &SessionResourceAllocation,
) {
    claim.purpose = ClaimPurpose::ProposalReplay;
    assert_eq!(
        claim.validate_allocation(allocation),
        Err(SessionError::AuthorityDenied)
    );

    claim.expected.checkpoint.owner.principal = PrincipalId::new("foreign-owner").unwrap();
    assert_eq!(claim.current().err(), Some(SessionError::ScopeDenied));
}
