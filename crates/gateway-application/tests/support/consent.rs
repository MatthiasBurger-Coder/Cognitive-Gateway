use gateway_application::sessions::*;

pub fn verified(binding: ActionBinding) -> VerifiedConsent {
    let authority = ConsentAuthority::new([7; 32]);
    let row = authority
        .sign(
            binding.clone(),
            binding.owner.principal.clone(),
            GrantState::Granted,
        )
        .unwrap();
    authority.verify(&row, &binding.owner, &binding, 1).unwrap()
}
