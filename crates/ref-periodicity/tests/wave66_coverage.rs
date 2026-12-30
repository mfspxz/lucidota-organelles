//! Wave66: closed schemas, exact-integer bound, non-finite diff rejection,
//! scalar parsed before array validation.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_periodicity::{detect, handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "detect",
        &json!({"timestamps":[0,60,120,180],"tolerance":0.001}),
    )
    .unwrap();
    assert_eq!(o["period"], json!(60.0));
    assert_eq!(o["periodic"], json!(true));
    let h = handle_op("histogram", &json!({"values":[0.5,1.5],"bin_width":1.0})).unwrap();
    assert_eq!(h["total"], json!(2));
}
#[test]
fn schema_closed_required_declared() {
    let want: [(&str, &[&str]); 2] = [
        ("detect", &["timestamps", "tolerance"]),
        ("histogram", &["values", "bin_width"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
            assert!(
                c.input_schema["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r == f),
                "{} required {f}",
                c.op
            );
        }
    }
}
#[test]
fn integers_beyond_exact_range_rejected_not_rounded() {
    // 2^53+1 rounds to 2^53 through as_f64: distinct timestamps would
    // collapse to a zero diff.
    let big = 9007199254740993u64;
    assert!(handle_op(
        "detect",
        &json!({"timestamps":[big, 9007199254740992u64, 9007199254740994u64],"tolerance":1})
    )
    .is_err());
    assert!(handle_op("histogram", &json!({"values":[big],"bin_width":1})).is_err());
}
#[test]
fn nonfinite_diff_rejected_not_null_stats() {
    // Finite timestamps whose range overflows: diffs become inf and the
    // scaled stats NaN, serialising as null.
    assert!(detect(&[-1.7e308, 1.7e308, 1.7e308], 1.0).is_err());
    assert!(handle_op(
        "detect",
        &json!({"timestamps":[-1.7e308,1.7e308,1.7e308],"tolerance":1})
    )
    .is_err());
}
#[test]
fn mistyped_scalar_not_masked_by_array() {
    let e = handle_op("detect", &json!({"timestamps":"x","tolerance":"y"})).unwrap_err();
    assert!(e.message.contains("tolerance"), "{}", e.message);
    let e = handle_op("histogram", &json!({"values":"x","bin_width":"y"})).unwrap_err();
    assert!(e.message.contains("bin_width"), "{}", e.message);
}
#[test]
fn guard_negative_zero_and_duplicate_timestamps() {
    let h = handle_op("histogram", &json!({"values":[-0.0,-1.5],"bin_width":1.0})).unwrap();
    assert_eq!(h["bins"].as_array().unwrap().len(), 2);
    let o = detect(&[5.0, 5.0, 5.0], 0.1).unwrap();
    assert_eq!(o["period"], json!(0.0));
    assert_eq!(o["periodic"], json!(false));
}
