//! Wave63 coverage: unknown fields, bounds before conversion, direct-API
//! cap; guard/property tests for already fail-closed semantics (HOLD Jan1).
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_auc::{auc_mann_whitney, handle_op, manifest, MAX_SIDE};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("auc", &json!({"pos":[0.9,0.8,0.4],"neg":[0.7,0.3]})).unwrap();
    assert!((r["auc"].as_f64().unwrap() - 5.0 / 6.0).abs() < 1e-12);
    assert_eq!(r["n_pos"], 3);
    assert_eq!(r["n_neg"], 2);
}

#[test]
fn unknown_fields_rejected_schema_closed() {
    // Extra fields were silently ignored; schema had no properties.
    assert!(handle_op("auc", &json!({"pos":[1],"neg":[0],"weights":[1]})).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}

#[test]
fn bounds_checked_before_element_conversion() {
    // pos was converted element-by-element before neg's cap was checked,
    // so a mistyped pos masked an over-cap neg.
    let e = handle_op("auc", &json!({"pos":[null],"neg":vec![0.0; MAX_SIDE + 1]})).unwrap_err();
    assert!(e.message.contains("out of range"), "{}", e.message);
    // Unknown field is reported before element conversion too.
    let e = handle_op("auc", &json!({"pos":[null],"neg":[0],"bogus":1})).unwrap_err();
    assert!(e.message.contains("unknown field"), "{}", e.message);
}

#[test]
fn direct_api_side_cap_is_nan_not_unbounded_alloc() {
    // The op caps each side at MAX_SIDE; the direct API allocated
    // pos+neg unbounded. Over-cap is undefined -> NaN, like empty.
    let pos = vec![1.0; MAX_SIDE + 1];
    assert!(auc_mann_whitney(&pos, &[0.0]).is_nan());
    let neg = vec![0.0; MAX_SIDE + 1];
    assert!(auc_mann_whitney(&[1.0], &neg).is_nan());
    assert_eq!(auc_mann_whitney(&[2.0], &[1.0]), 1.0);
}

#[test]
fn guard_unknown_op_not_found_before_shape() {
    // Already fail-closed: pin it.
    assert_eq!(
        handle_op("aucc", &json!([1, 0])).unwrap_err().code,
        "not_found"
    );
    assert_eq!(
        handle_op("auc", &json!([1, 0])).unwrap_err().code,
        "rejected"
    );
}

#[test]
fn property_large_all_ties_exactly_half_and_complement() {
    // Rank sums stay exact in f64 at scale: all-ties is exactly 0.5,
    // and swapping sides complements.
    let pos = vec![0.5; 100_000];
    let neg = vec![0.5; 100_000];
    assert_eq!(auc_mann_whitney(&pos, &neg), 0.5);
    let a: Vec<f64> = (0..1000).map(|i| (i % 7) as f64).collect();
    let b: Vec<f64> = (0..1000).map(|i| (i % 5) as f64).collect();
    assert!((auc_mann_whitney(&a, &b) + auc_mann_whitney(&b, &a) - 1.0).abs() < 1e-12);
}
