use ref_string_sim::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    // Padded strings are distinct strings, not identities: similarity is
    // meaningful and must not be rejected or trimmed.
    let v = handle_op("similarity", &json!({"a": " a", "b": "a"})).unwrap();
    assert!(v["jaro"].as_f64().unwrap() < 1.0);
    let v = handle_op("similarity", &json!({"a": "abc", "b": "abc"})).unwrap();
    assert_eq!(v["jaro_winkler"], json!(1.0));
    for bad in [json!("x"), json!([1]), json!(null), json!(7)] {
        assert!(handle_op("similarity", &bad).is_err(), "{bad}");
    }
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}

// The one defect class found in this crate: unknown/typo'd fields were
// silently ignored. Five shapes, each must be rejected.
#[test]
fn unknown_extra_field_rejected() {
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "c": "z"})).is_err());
}

#[test]
fn typo_field_shadowing_rejected() {
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "aa": "z"})).is_err());
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "bb": "z"})).is_err());
}

#[test]
fn case_variant_and_padded_keys_rejected() {
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "A": "z"})).is_err());
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "a ": "z"})).is_err());
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", " b": "z"})).is_err());
}

#[test]
fn config_like_extra_fields_rejected_not_ignored() {
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "threshold": 0.5})).is_err());
    assert!(handle_op(
        "similarity",
        &json!({"a": "x", "b": "y", "normalize": true})
    )
    .is_err());
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "metric": "jaro"})).is_err());
}

#[test]
fn null_and_nested_extra_fields_rejected() {
    assert!(handle_op("similarity", &json!({"a": "x", "b": "y", "extra": null})).is_err());
    assert!(handle_op(
        "similarity",
        &json!({"a": "x", "b": "y", "opts": {"deep": [1]}})
    )
    .is_err());
}
