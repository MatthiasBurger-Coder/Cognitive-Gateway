use super::*;

#[test]
fn canonical_argument_conversion_rejects_non_object_and_nested_values() {
    assert_eq!(
        typed_arguments(&Value::Array(vec![])),
        Err(ProposalError::InvalidProposal)
    );
    assert_eq!(
        typed_arguments(&serde_json::json!({"nested": {"value": true}})),
        Err(ProposalError::InvalidProposal)
    );
}

#[test]
fn canonical_request_projection_rejects_decimal_and_collection_values() {
    let key = NonEmptyText::new("value").unwrap();
    let decimal = std::collections::BTreeMap::from([(
        key.clone(),
        TypedValue::Decimal(gateway_domain::DecimalValue::new(1, 1).unwrap()),
    )]);
    let set =
        std::collections::BTreeMap::from([(key, TypedValue::Set(vec![TypedValue::Integer(1)]))]);
    assert_eq!(
        arguments_json(&decimal),
        Err(ProposalError::InvalidProposal)
    );
    assert_eq!(arguments_json(&set), Err(ProposalError::InvalidProposal));
}

#[test]
fn connector_arguments_preserve_signed_limits_and_reject_lossy_or_ambiguous_values() {
    use serde_json::json;
    for value in [i64::MIN, 0, i64::MAX] {
        let arguments = typed_arguments(&json!({"count": value})).unwrap();
        assert_eq!(arguments_json(&arguments).unwrap(), json!({"count": value}));
        assert_eq!(
            arguments.get(&NonEmptyText::new("count").unwrap()),
            Some(&TypedValue::Integer(value))
        );
    }
    for value in [
        json!({"": true}),
        json!({"count": u64::MAX}),
        json!({"count": 1.5}),
        json!({"first": true, "second": null}),
        json!({"first": true, "second": ["nested"]}),
    ] {
        assert!(matches!(
            typed_arguments(&value),
            Err(ProposalError::InvalidProposal)
        ));
    }
}
