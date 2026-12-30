use ref_fractional_hdc::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op(
        "bundle",
        &json!({"hvs":[[[1,0],[0,0]],[[0,0],[1,0]]],"weights":[2.0,-1.0]}),
    )
    .unwrap();
    assert_eq!(r["result"].as_array().unwrap().len(), 2);
    let r = handle_op("similarity", &json!({"X":[[0,0]],"Y":[[1,0]]})).unwrap();
    assert_eq!(r["similarity"], 0.0);
    let r = handle_op(
        "cleanup",
        &json!({"query":[[1,0]],"codebook":[[[1,0]],[[0,1]] ]}),
    )
    .unwrap();
    assert_eq!(r["index"], 0);
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op("bind", &json!({"X":[[1,0]],"Y":[[1,0]],"bogus":1})).is_err());
    assert!(handle_op("fractional_power", &json!({"Y":[[1,0]],"alphas":1})).is_err());
    assert!(handle_op("bundle", &json!({"hvs":[[[1,0]]],"weight":[1.0]})).is_err());
    assert!(handle_op("cleanup", &json!({"query":[[1,0]],"codebooks":[[[1,0]]]})).is_err());
    assert!(handle_op(
        "encode_sequence",
        &json!({"items":[[[1,0]]],"poss":[[1,0]]})
    )
    .is_err());
    assert!(handle_op("bind", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    // Known-but-unported op stays rejected, not not_found.
    assert_eq!(
        handle_op("random_hv", &json!({})).unwrap_err().code,
        "rejected"
    );
}
#[test]
fn scaled_arithmetic_no_overflow() {
    // Huge-component similarity stays rejected (wave24 semantics).
    assert!(handle_op("similarity", &json!({"X":[[1e308,1e308]],"Y":[[1.0,1.0]]})).is_err());
    let r = handle_op("similarity", &json!({"X":[[1e-308,0.0]],"Y":[[1.0,0.0]]})).unwrap();
    assert!(
        (r["similarity"].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{r}"
    );
    // Huge equal weights: sum overflowed to inf and was rejected.
    assert!(handle_op(
        "bundle",
        &json!({"hvs":[[[1,0]],[[0,1]]],"weights":[1e308,1e308]})
    )
    .is_ok());
    // Huge hv: norm inf, result silently zeroed by inf division.
    let r = handle_op("bundle", &json!({"hvs":[[[1e308,0.0]]]})).unwrap();
    assert!(
        (r["result"][0][0].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{r}"
    );
    // Unbind with huge Y: denom inf -> inverse 0 -> silent zero result.
    let r = handle_op("unbind", &json!({"Z":[[1e308,0.0]],"Y":[[1e308,0.0]]})).unwrap();
    assert!(
        (r["result"][0][0].as_f64().unwrap() - 1.0).abs() < 1e-9,
        "{r}"
    );
    // Fractional power magnitude overflow.
    let r = handle_op("fractional_power", &json!({"Y":[[1e308,1e308]],"alpha":1})).unwrap();
    assert!(
        (r["result"][0][0].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-9,
        "{r}"
    );
}
#[test]
fn cleanup_tie_first_and_negative_zero() {
    // Equal scores: numpy argmax convention is first index.
    let r = handle_op(
        "cleanup",
        &json!({"query":[[1,0]],"codebook":[[[1,0]],[[1,0]],[[0,1]] ]}),
    )
    .unwrap();
    assert_eq!(r["index"], 0, "tie must pick first, got {r}");
    let r = handle_op("similarity", &json!({"X":[[-0.0,1.0]],"Y":[[1.0,0.0]]})).unwrap();
    let s = r["similarity"].as_f64().unwrap();
    assert_eq!(s, 0.0);
    assert!(s.is_sign_positive(), "-0.0 similarity");
    let r = handle_op("bind", &json!({"X":[[-0.0,0.0]],"Y":[[1.0,0.0]]})).unwrap();
    assert!(
        r["result"][0][0].as_f64().unwrap().is_sign_positive(),
        "-0.0 component {r}"
    );
}
#[test]
fn unbounded_list_work_capped() {
    // Total elements across a hypervector list capped at 1_000_000.
    let hv = vec![0; 8192];
    let hvs: Vec<_> = (0..129).map(|_| json!(hv)).collect();
    assert!(handle_op("bundle", &json!({"hvs":hvs})).is_err());
    // encode_sequence work: items x dim^2 (naive DFT per item) capped.
    let item: Vec<_> = (0..64).map(|_| json!([1, 0])).collect();
    let items: Vec<_> = (0..3000).map(|_| json!(item)).collect();
    let pos: Vec<_> = (0..64).map(|_| json!([1, 0])).collect();
    assert!(handle_op("encode_sequence", &json!({"items":items,"pos":pos})).is_err());
}
#[test]
fn similarity_clamped_to_unit_range() {
    for v in [
        json!([[0.1, 0.2], [0.3, 0.7], [-1.3, 2.9]]),
        json!([[3.0, 4.0]]),
    ] {
        let r = handle_op("similarity", &json!({"X":v,"Y":v})).unwrap();
        let s = r["similarity"].as_f64().unwrap();
        assert!(s <= 1.0 && s > 0.999999999, "self-similarity {s}");
    }
}
