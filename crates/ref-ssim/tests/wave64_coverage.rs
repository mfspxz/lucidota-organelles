//! Wave64: closed schema (optionals declared), exact-integer bound,
//! shape/cap/params validated before sample conversion.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_ssim::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("ssim", &json!({"x":[1,2,3],"y":[1,2,4]})).unwrap();
    assert!((o["ssim"].as_f64().unwrap() - 0.9893996439301496).abs() < 1e-12);
    assert_eq!(o["n"], json!(3));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in ["x", "y", "dynamic_range", "k1", "k2"] {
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
    // 2^53+1 rounds to 2^53: distinct samples looked identical (ssim 1).
    assert!(handle_op(
        "ssim",
        &json!({"x":[9007199254740993u64],"y":[9007199254740992u64]})
    )
    .is_err());
    assert!(handle_op("ssim", &json!({"x":[-9007199254740993i64],"y":[0]})).is_err());
    let o = handle_op(
        "ssim",
        &json!({"x":[9007199254740992u64],"y":[9007199254740992u64]}),
    )
    .unwrap();
    assert_eq!(o["ssim"].as_f64().unwrap(), 1.0);
}
#[test]
fn cap_and_params_validated_before_sample_conversion() {
    // Over-cap x of nulls: cap error, not element-conversion error, and
    // no unbounded conversion work before the cap fires.
    let e = handle_op("ssim", &json!({"x":vec![json!(null);1_000_001],"y":[1]})).unwrap_err();
    assert!(
        e.message.contains("capped") || e.message.contains("length"),
        "{}",
        e.message
    );
    // Mistyped optional reported before mistyped sample elements.
    let e = handle_op("ssim", &json!({"x":[null],"y":[1],"k1":"x"})).unwrap_err();
    assert!(e.message.contains("k1"), "{}", e.message);
    // Length mismatch reported before element conversion.
    let e = handle_op("ssim", &json!({"x":[null,null],"y":[1]})).unwrap_err();
    assert!(e.message.contains("length"), "{}", e.message);
}
#[test]
fn guard_negative_zero_samples_identical_to_zero() {
    let o = handle_op("ssim", &json!({"x":[-0.0,-0.0],"y":[0.0,0.0]})).unwrap();
    assert_eq!(o["ssim"].as_f64().unwrap(), 1.0);
    assert_eq!(o["ssim"].as_f64().unwrap().signum(), 1.0);
}
#[test]
fn property_symmetry_and_identity() {
    let a = handle_op("ssim", &json!({"x":[1,5,9,2],"y":[2,5,7,2]})).unwrap()["ssim"]
        .as_f64()
        .unwrap();
    let b = handle_op("ssim", &json!({"x":[2,5,7,2],"y":[1,5,9,2]})).unwrap()["ssim"]
        .as_f64()
        .unwrap();
    assert!((a - b).abs() < 1e-15, "{a} {b}");
    assert!((-1.0..=1.0).contains(&a));
}
