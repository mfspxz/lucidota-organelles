//! Wave64: closed schema (optionals declared), exact-integer bound,
//! optional-field validation before dimension checks.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_serpentina::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "assess",
        &json!({"length":2,"width":2,"height":2,"mass":1,"b":0,"k":0}),
    )
    .unwrap();
    assert_eq!(o["sphericity_index"].as_f64().unwrap(), 1.0);
    assert_eq!(o["recovery_priority"].as_f64().unwrap(), 0.1);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in [
            "length",
            "width",
            "height",
            "mass",
            "b",
            "k",
            "neck_lever",
            "max_index",
        ] {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn integer_beyond_exact_f64_rejected_not_rounded() {
    // 2^53+1 rounds through as_f64 (auc wave32 / gini wave63 reject).
    assert!(handle_op(
        "assess",
        &json!({"length":9007199254740993u64,"width":1,"height":1,"mass":1})
    )
    .is_err());
    assert!(handle_op(
        "assess",
        &json!({"length":1,"width":1,"height":1,"mass":9007199254740993u64})
    )
    .is_err());
    // Exactly 2^53 is representable and stays accepted (cube).
    let big = 9007199254740992u64;
    let o = handle_op(
        "assess",
        &json!({"length":big,"width":big,"height":big,"mass":1,"b":0,"k":0}),
    )
    .unwrap();
    assert_eq!(o["sphericity_index"].as_f64().unwrap(), 1.0);
}
#[test]
fn mistyped_optional_not_masked_by_dimension_error() {
    // Optional fields are validated before dimension positivity, so a
    // mistyped b is reported as b, not hidden behind the length error.
    let e = handle_op(
        "assess",
        &json!({"length":-1,"width":1,"height":1,"mass":1,"b":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains('b'), "{}", e.message);
    let e = handle_op(
        "assess",
        &json!({"length":-1,"width":1,"height":1,"mass":1,"max_index":null}),
    )
    .unwrap_err();
    assert!(e.message.contains("max_index"), "{}", e.message);
}
#[test]
fn guard_negative_zero_optional_equals_zero_and_dims_rejected() {
    let a = handle_op(
        "assess",
        &json!({"length":1,"width":1,"height":1,"mass":1,"b":-0.0,"k":-0.0}),
    )
    .unwrap();
    let b = handle_op(
        "assess",
        &json!({"length":1,"width":1,"height":1,"mass":1,"b":0,"k":0}),
    )
    .unwrap();
    assert_eq!(a, b);
    assert!(handle_op(
        "assess",
        &json!({"length":-0.0,"width":1,"height":1,"mass":1})
    )
    .is_err());
}
#[test]
fn property_scale_invariance_cube() {
    for s in [1e-100, 1e-10, 1.0, 1e10, 1e100] {
        let o = handle_op(
            "assess",
            &json!({"length":s,"width":s,"height":s,"mass":1,"b":0,"k":0}),
        )
        .unwrap();
        assert!(
            (o["sphericity_index"].as_f64().unwrap() - 1.0).abs() < 1e-12,
            "{s}"
        );
        assert!(
            (o["flatness_index"].as_f64().unwrap() - 1.0).abs() < 1e-12,
            "{s}"
        );
    }
}
