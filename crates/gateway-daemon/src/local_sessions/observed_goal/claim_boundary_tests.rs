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

#[test]
fn claim_refuses_relative_missing_and_empty_store_definitions() {
    if std::env::var_os("CG_COGNITIVE_TEST_DATABASE").is_none() {
        return;
    }
    let fixture = super::super::source::boundary_tests::Fixture::new();
    let mut host = fixture.access().current().unwrap();
    let store_file = host.sessions.as_ref().unwrap().store_file.clone();
    assert!(StoreDefinition::capture(&host).is_ok());

    host.sessions.as_mut().unwrap().store_file = "relative-store".into();
    assert_eq!(
        StoreDefinition::capture(&host).err(),
        Some(SessionError::InvalidInput)
    );

    let empty = store_file.with_extension("empty-claim-fixture");
    host.sessions.as_mut().unwrap().store_file = empty.clone();
    assert_eq!(
        StoreDefinition::capture(&host).err(),
        Some(SessionError::Unavailable)
    );
    std::fs::write(&empty, "").unwrap();
    assert_eq!(
        StoreDefinition::capture(&host).err(),
        Some(SessionError::Unavailable)
    );

    host.sessions = None;
    assert_eq!(
        StoreDefinition::capture(&host).err(),
        Some(SessionError::UnsupportedCapability)
    );
}
