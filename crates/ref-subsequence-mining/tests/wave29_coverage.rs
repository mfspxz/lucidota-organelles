use ref_subsequence_mining::{handle_op, mine};
use serde_json::json;
fn seqs() -> serde_json::Value {
    json!([["a", "b"], ["a", "b", "c"]])
}
#[test]
fn mistyped_max_len_rejected_absent_defaults() {
    for bad in [json!("3"), json!(null), json!(2.5), json!(-1), json!(true)] {
        assert!(
            handle_op(
                "mine",
                &json!({"sequences":seqs(),"min_support":1,"max_len":bad})
            )
            .is_err(),
            "{bad}"
        );
    }
    let o = handle_op("mine", &json!({"sequences":seqs(),"min_support":2})).unwrap();
    assert!(o["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["pattern"] == json!(["a", "b"])));
}
#[test]
fn mistyped_or_huge_min_support_rejected() {
    for bad in [
        json!("1"),
        json!(null),
        json!(-1),
        json!(1.5),
        json!(u64::MAX),
    ] {
        assert!(
            handle_op("mine", &json!({"sequences":seqs(),"min_support":bad})).is_err(),
            "{bad}"
        );
    }
    assert!(handle_op("mine", &json!({"sequences":"x","min_support":1})).is_err());
    assert!(handle_op("mine", &json!({"sequences":[[1,2]],"min_support":1})).is_err());
}
#[test]
fn token_bounds_enforced() {
    let long = "x".repeat(257);
    assert!(handle_op("mine", &json!({"sequences":[[long,"b"]],"min_support":1})).is_err());
    assert!(mine(&[vec!["".into(), "b".into()]], 1, 2).is_err());
    assert!(mine(&[vec!["x".repeat(257), "b".into()]], 1, 2).is_err());
    // Boundary: 256-char token is valid.
    assert!(mine(&[vec!["x".repeat(256), "b".into()]], 1, 2).is_ok());
}
#[test]
fn sequence_count_bounded() {
    let many: Vec<Vec<String>> = (0..10_001).map(|_| vec!["a".into(), "b".into()]).collect();
    assert!(mine(&many, 1, 2).is_err());
}
#[test]
fn overlapping_support_occurrences_exact() {
    let s = vec![
        vec!["a".into(), "a".into(), "a".into()],
        vec!["a".into(), "a".into()],
    ];
    let o = mine(&s, 2, 2).unwrap();
    let p = &o["patterns"][0];
    assert_eq!(p["pattern"], json!(["a", "a"]));
    assert_eq!(p["support"], json!(2));
    assert_eq!(p["occurrences"], json!(3));
    assert_eq!(p["maximal"], json!(true));
    assert_eq!(o["sequences"], json!(2));
}
#[test]
fn pattern_output_bounded() {
    // 1000 distinct tokens, max_len 16, min_support 1 -> ~15k patterns.
    let s: Vec<Vec<String>> = vec![(0..1000).map(|i| format!("t{i}")).collect()];
    assert!(mine(&s, 1, 16).is_err());
}
