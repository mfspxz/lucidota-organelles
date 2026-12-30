use ref_sparse_wta::{handle_op, top_k_mask};
use serde_json::json;
#[test]
fn unknown_stray_nonobject_rejected() {
    assert!(handle_op("expand", &json!({"values":[1],"m":4,"k":1})).is_err());
    assert!(handle_op("top_k_mask", &json!({"values":[1],"k":1,"salt":"s"})).is_err());
    assert!(handle_op("hamming", &json!({"a":[1],"b":[1],"m":4})).is_err());
    assert!(handle_op("expand", &json!([[1], 4])).is_err());
}
#[test]
fn unbounded_rejected() {
    assert!(handle_op("expand", &json!({"values":vec![1.0;1_000_001],"m":4})).is_err());
    assert!(handle_op("top_k_mask", &json!({"values":vec![1.0;1_000_001],"k":1})).is_err());
    assert!(handle_op(
        "hamming",
        &json!({"a":vec![1.0;1_000_001],"b":vec![1.0;1_000_001]})
    )
    .is_err());
}
#[test]
fn top_k_direct_nan_no_panic() {
    assert_eq!(top_k_mask(&[1.0, f64::NAN, 2.0], 1), vec![0, 0, 1]);
    assert_eq!(top_k_mask(&[1.0, f64::NAN, 2.0], 2), vec![1, 0, 1]);
    assert_eq!(top_k_mask(&[f64::INFINITY, 1.0], 1), vec![1, 0]);
    assert_eq!(top_k_mask(&[1.0, 2.0], -5), vec![0, 0]);
}
#[test]
fn hamming_exact_large_integers() {
    assert_eq!(
        handle_op(
            "hamming",
            &json!({"a":[9007199254740993u64],"b":[9007199254740992u64]})
        )
        .unwrap()["hamming"],
        json!(1)
    );
    assert_eq!(
        handle_op(
            "hamming",
            &json!({"a":[10000000000000000000u64],"b":[1e19]})
        )
        .unwrap()["hamming"],
        json!(0)
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":[-0.0,1],"b":[0,1.5]})).unwrap()["hamming"],
        json!(1)
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":[],"b":[]})).unwrap()["hamming"],
        json!(0)
    );
}
#[test]
fn expand_negative_zero_normalized() {
    // default salt signs are all - for i=0, so 0.0 accumulates -0.0 entries
    let out = handle_op("expand", &json!({"values":[0.0],"m":1})).unwrap();
    assert!(
        out["vector"][0].as_f64().unwrap().is_sign_positive(),
        "{}",
        out["vector"][0]
    );
}
#[test]
fn exact_ties_and_expand_default() {
    assert_eq!(
        handle_op("top_k_mask", &json!({"values":[-1,-1,-2],"k":1})).unwrap()["mask"],
        json!([1, 0, 0])
    );
    let out = handle_op("expand", &json!({"values":[],"m":2})).unwrap();
    assert_eq!(out["vector"], json!([0.0, 0.0]));
    assert_eq!(
        handle_op("bogus", &json!({"values":"x"})).unwrap_err().code,
        "not_found"
    );
}
