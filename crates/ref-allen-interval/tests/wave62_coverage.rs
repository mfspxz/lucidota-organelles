//! Wave62 coverage: unknown fields/op, closed schemas; guards for the
//! classes this crate already handled (HOLD Jan1).
use ref_allen_interval::{compose, handle_op, inverse, manifest, relate, RELATIONS};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let o = handle_op("relate", &json!({"a": [0, 10], "b": [10, 20]})).unwrap();
    assert_eq!(o, json!({"relation": "meets", "inverse": "met_by"}));
    let o = handle_op(
        "compose",
        &json!({"first": "overlaps", "second": "overlaps"}),
    )
    .unwrap();
    assert_eq!(o["possible"], json!(["before", "meets", "overlaps"]));
}

#[test]
fn unknown_field_relate_rejected() {
    // Extra fields were silently ignored.
    assert!(handle_op("relate", &json!({"a": [0, 1], "b": [2, 3], "c": [4, 5]})).is_err());
    assert!(handle_op(
        "relate",
        &json!({"a": [0, 1], "b": [2, 3], "relation": "before"})
    )
    .is_err());
}

#[test]
fn unknown_field_compose_and_closed_schema() {
    assert!(handle_op(
        "compose",
        &json!({"first": "before", "second": "before", "third": "before"})
    )
    .is_err());
    // Schemas were bare {"type":"object"}: no required, open properties.
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["required"].is_array(), "{}", c.op);
    }
}

#[test]
fn unknown_op_not_found_before_shape() {
    // Unknown op was masked by the object-shape check ("rejected").
    let e = handle_op("relateX", &json!([])).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("relate", &json!([])).unwrap_err();
    assert_eq!(e.code, "rejected");
}

#[test]
fn guard_relation_names_and_endpoints() {
    // Already fail-closed before wave62; pinned so strictness work
    // cannot silently loosen them.
    assert!(compose(" before", "before").is_err());
    assert!(compose("Before", "before").is_err());
    assert!(handle_op("relate", &json!({"a": [0, 0], "b": [1, 2]})).is_err());
    assert!(handle_op("relate", &json!({"a": ["0", 1], "b": [1, 2]})).is_err());
    assert!(handle_op("relate", &json!({"a": [0, null], "b": [1, 2]})).is_err());
    assert_eq!(inverse(" before"), None);
}

#[test]
fn guard_grid_inverse_symmetry() {
    // Exhaustive endpoint grid: relate(b,a) is always inverse(relate(a,b)),
    // and compose with equals is identity for every relation.
    for a1 in 0..4 {
        for a2 in a1 + 1..5 {
            for b1 in 0..4 {
                for b2 in b1 + 1..5 {
                    let r = relate((a1 as f64, a2 as f64), (b1 as f64, b2 as f64)).unwrap();
                    let inv = relate((b1 as f64, b2 as f64), (a1 as f64, a2 as f64)).unwrap();
                    assert_eq!(inverse(r), Some(inv), "{a1} {a2} {b1} {b2}");
                }
            }
        }
    }
    for r in RELATIONS {
        assert_eq!(compose("equals", r).unwrap(), vec![r]);
    }
}
