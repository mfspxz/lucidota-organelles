//! Wave67: closed schemas, exact-integer bound, x0/y0 parsed before inputs.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_fold_change::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("step", &json!({"u":2,"x":1,"y":0})).unwrap();
    assert_eq!(o, json!({"x":2.0,"y":2.0}));
    let s = handle_op("series", &json!({"inputs":[2,2]})).unwrap();
    assert_eq!(s["series"], json!([[2.0, 2.0], [2.0, 1.0]]));
    assert_eq!(s["n"], 2);
}
#[test]
fn schema_closed_optionals_declared() {
    let want: [(&str, &[&str]); 2] = [
        (
            "step",
            &["u", "x", "y", "dt", "gain", "decay_x", "decay_y", "eps"],
        ),
        (
            "series",
            &[
                "inputs", "x0", "y0", "dt", "gain", "decay_x", "decay_y", "eps",
            ],
        ),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in want.iter().find(|(op, _)| *op == c.op).unwrap().1 {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "series" {
            assert_eq!(c.input_schema["properties"]["inputs"]["maxItems"], 100000);
        }
    }
}
#[test]
fn integers_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("step", &json!({"u":0,"x":big,"y":0,"dt":0})).is_err());
    assert!(handle_op("series", &json!({"inputs":[big]})).is_err());
    assert!(handle_op("step", &json!({"u":0,"x":1,"y":0,"gain":big})).is_err());
}
#[test]
fn mistyped_x0_not_masked_by_inputs_shape() {
    let e = handle_op("series", &json!({"inputs":"x","x0":"y"})).unwrap_err();
    assert!(e.message.contains("x0"), "{}", e.message);
    let e = handle_op("series", &json!({"y0":"y"})).unwrap_err();
    assert!(e.message.contains("y0"), "{}", e.message);
}
#[test]
fn guard_dt_zero_identity_and_negative_zero() {
    let o = handle_op("step", &json!({"u":5,"x":-0.0,"y":-0.0,"dt":0})).unwrap();
    assert_eq!(o, json!({"x":0.0,"y":0.0}));
    assert!(!o["x"].as_f64().unwrap().is_sign_negative());
}
#[test]
fn guard_empty_series_and_param_ranges() {
    let s = handle_op("series", &json!({"inputs":[]})).unwrap();
    assert_eq!(s, json!({"series":[],"n":0}));
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"eps":0})).is_err());
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"dt":-1})).is_err());
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"bogus":1})).is_err());
}
