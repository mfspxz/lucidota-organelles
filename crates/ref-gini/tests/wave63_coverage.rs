//! Wave63 coverage: unknown fields, exact-integer bound; guard/property
//! tests for already fail-closed semantics (HOLD Jan1).
//! Composition: 1 valid + 2 defect + 3 guard/property — this crate had
//! fewer defect classes than the pattern assumes; none invented.
use ref_gini::{gini_coefficient, handle_op, manifest};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("gini", &json!({"values":[1,2,3,4]})).unwrap();
    assert_eq!(r["gini"], json!(0.25));
    assert_eq!(r["n"], 4);
    // Empty input is the documented 0.0, preserved.
    let r = handle_op("gini", &json!({"values":[]})).unwrap();
    assert_eq!(r["gini"], json!(0.0));
    assert_eq!(r["n"], 0);
}

#[test]
fn unknown_fields_rejected_schema_closed() {
    assert!(handle_op("gini", &json!({"values":[1,2],"weights":[1,1]})).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}

#[test]
fn integer_beyond_exact_f64_rejected_not_rounded() {
    // 2^53+1 rounds to 2^53 through as_f64 (ref-auc rejects this since
    // wave32; gini silently accepted the rounded value).
    assert!(handle_op("gini", &json!({"values":[9007199254740993u64, 0]})).is_err());
    assert!(handle_op("gini", &json!({"values":[u64::MAX, 0]})).is_err());
    // Exactly 2^53 is representable and stays accepted.
    let r = handle_op("gini", &json!({"values":[9007199254740992u64, 0]})).unwrap();
    assert_eq!(r["gini"], json!(0.5));
}

#[test]
fn guard_unknown_op_not_found_before_shape() {
    assert_eq!(
        handle_op("ginii", &json!([1, 2])).unwrap_err().code,
        "not_found"
    );
    assert_eq!(
        handle_op("gini", &json!([1, 2])).unwrap_err().code,
        "rejected"
    );
    // Cap fires before element conversion (already true; pinned).
    let e = handle_op("gini", &json!({"values":vec![json!(null); 1_000_001]})).unwrap_err();
    assert!(e.message.contains("out of range"), "{}", e.message);
}

#[test]
fn property_scale_invariance_exact_at_extremes() {
    let base = gini_coefficient(&[1.0, 2.0, 3.0, 4.0]).unwrap();
    for scale in [1e150, 1e-150, 1e100, 1e-100] {
        let xs: Vec<f64> = [1.0, 2.0, 3.0, 4.0].iter().map(|x| x * scale).collect();
        let g = gini_coefficient(&xs).unwrap();
        assert!((g - base).abs() < 1e-12, "scale {scale}: {g} vs {base}");
    }
}

#[test]
fn property_result_range_and_negative_zero() {
    // Coefficient stays in [0, (n-1)/n]; -0.0 is a zero, output +0.0.
    for n in [2usize, 3, 10, 101] {
        let mut xs = vec![0.0; n];
        xs[n - 1] = 1.0;
        let g = gini_coefficient(&xs).unwrap();
        assert!((g - (n - 1) as f64 / n as f64).abs() < 1e-15, "n={n} g={g}");
    }
    let g = gini_coefficient(&[-0.0, -0.0]).unwrap();
    assert_eq!(g.to_string(), "0");
}
