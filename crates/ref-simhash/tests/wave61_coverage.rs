//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_simhash::{fingerprint, handle_op, manifest};
use serde_json::json;

#[test]
fn valid_fingerprint_and_distance_preserved() {
    let a = handle_op("fingerprint", &json!({"features":["Alpha","beta"]})).unwrap();
    let b = handle_op("fingerprint", &json!({"features":["beta","alpha"]})).unwrap();
    assert_eq!(a["fingerprint"], b["fingerprint"]);
    // duplicate features are weighted multiplicity, preserved
    let o = fingerprint(&[("a".into(), 1.0), ("a".into(), 1.0)]).unwrap();
    assert_eq!(o["features"], 2);
    assert_eq!(o["total_weight"], 2.0);
    // internal-space token preserved
    assert!(fingerprint(&[("alpha beta".into(), 1.0)]).is_ok());
    let d = handle_op(
        "distance",
        &json!({"a":"0000000000000000","b":"ffffffffffffffff"}),
    )
    .unwrap();
    assert_eq!(d["hamming"], 64);
    // uppercase hex acceptance is pre-existing wave30 semantics, preserved
    let d = handle_op(
        "distance",
        &json!({"a":"0123456789ABCDEF","b":"0123456789abcdef"}),
    )
    .unwrap();
    assert_eq!(d["hamming"], 0);
}

#[test]
fn unknown_top_level_fields_rejected() {
    assert!(handle_op("fingerprint", &json!({"features":["a"],"feature":[]})).is_err());
    assert!(handle_op(
        "distance",
        &json!({"a":"0000000000000000","b":"0000000000000000","c":"0000000000000000"})
    )
    .is_err());
}

#[test]
fn unknown_feature_fields_rejected_and_schemas_closed() {
    // typo'd weight was silently ignored (weight defaulted) before wave61
    assert!(handle_op(
        "fingerprint",
        &json!({"features":[{"token":"a","weigth":2.0}]})
    )
    .is_err());
    for c in &manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}

#[test]
fn unknown_op_is_not_found_before_input_shape() {
    let e = handle_op("bogus", &json!([1])).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
}

#[test]
fn padded_blank_or_control_tokens_rejected() {
    // case was folded but padding was hashed as a distinct token, and
    // whitespace-only tokens were accepted, before wave61
    for tok in [" alpha", "alpha ", "   ", "a\nb", "\t"] {
        assert!(fingerprint(&[(tok.into(), 1.0)]).is_err(), "{tok:?}");
        assert!(handle_op("fingerprint", &json!({"features":[tok]})).is_err());
    }
}

#[test]
fn feature_count_cap_checked_before_conversion() {
    let mut feats: Vec<serde_json::Value> = vec![json!("a"); 10_001];
    feats[10_000] = json!(42);
    let e = handle_op("fingerprint", &json!({"features": feats})).unwrap_err();
    assert!(e.message.contains("10000"), "{e}");
}
