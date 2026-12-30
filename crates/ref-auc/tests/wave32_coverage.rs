// Wave32: ref-auc was 7-test (159 LOC).
use ref_auc::{auc_mann_whitney, handle_op};
use serde_json::json;
#[test]
fn exact_new_values() {
    // pos ranks: 0.2->2, 0.6->4 ; (6 - 3) / (2*2) = 0.75
    let r = handle_op("auc", &json!({"pos":[0.2,0.6],"neg":[0.1,0.5]})).unwrap();
    assert!((r["auc"].as_f64().unwrap() - 0.75).abs() < 1e-12);
    assert_eq!(auc_mann_whitney(&[3.0], &[1.0, 2.0]), 1.0);
}
#[test]
fn integer_beyond_exact_f64_rejected_not_rounded_to_tie() {
    // 2^53+1 rounds to 2^53 in f64: was silently read as a tie (auc 0.5)
    assert!(handle_op(
        "auc",
        &json!({"pos":[9007199254740993u64],"neg":[9007199254740992u64]})
    )
    .is_err());
    assert!(handle_op("auc", &json!({"pos":[-9007199254740993i64],"neg":[0]})).is_err());
    // exactly 2^53 is representable and stays accepted
    let r = handle_op("auc", &json!({"pos":[9007199254740992u64],"neg":[0]})).unwrap();
    assert_eq!(r["auc"], json!(1.0));
}
#[test]
fn sides_bounded() {
    let big = json!({"pos": vec![1.0; 1_000_001], "neg":[0.0]});
    assert!(handle_op("auc", &big).is_err());
    let big2 = json!({"pos":[1.0], "neg": vec![0.0; 1_000_001]});
    assert!(handle_op("auc", &big2).is_err());
}
#[test]
fn public_non_finite_is_nan_not_fake_finite() {
    assert!(auc_mann_whitney(&[f64::NAN], &[0.0]).is_nan());
    assert!(auc_mann_whitney(&[1.0], &[f64::INFINITY]).is_nan());
    assert!(auc_mann_whitney(&[], &[0.0]).is_nan());
}
#[test]
fn non_object_and_unknown_op() {
    assert!(handle_op("auc", &json!([[1], [0]])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"pos":[1],"neg":[0]}))
            .unwrap_err()
            .code,
        "not_found"
    );
}
#[test]
fn large_perfect_separation_exact() {
    let pos: Vec<f64> = (0..10_000).map(|i| 100_000.0 + i as f64).collect();
    let neg: Vec<f64> = (0..10_000).map(|i| i as f64).collect();
    assert_eq!(auc_mann_whitney(&pos, &neg), 1.0);
    assert_eq!(auc_mann_whitney(&neg, &pos), 0.0);
}
