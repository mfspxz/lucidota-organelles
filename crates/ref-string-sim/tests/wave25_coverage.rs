use ref_string_sim::{basename, handle_op, jaro, jaro_winkler, normalized_levenshtein};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} vs {b}");
}
#[test]
fn exact_values() {
    approx(jaro("MARTHA", "MARHTA"), 0.9444444444444445);
    approx(jaro_winkler("MARTHA", "MARHTA"), 0.9611111111111111);
    approx(jaro("kitten", "sitting"), 0.746031746031746);
    approx(normalized_levenshtein("kitten", "sitting"), 1.0 - 3.0 / 7.0);
    approx(normalized_levenshtein("abc", "abd"), 1.0 - 1.0 / 3.0);
}
#[test]
fn empty_and_identical() {
    let v = handle_op("similarity", &json!({"a":"","b":""})).unwrap();
    assert_eq!(v["jaro_winkler"], json!(1.0));
    assert_eq!(v["normalized_levenshtein"], json!(1.0));
    let v = handle_op("similarity", &json!({"a":"","b":"a"})).unwrap();
    assert_eq!(v["jaro"], json!(0.0));
    assert_eq!(v["normalized_levenshtein"], json!(0.0));
}
#[test]
fn symmetry_and_range() {
    for (a, b) in [("flaw", "lawn"), ("abc", "xyz"), ("hello", "hallo")] {
        approx(jaro(a, b), jaro(b, a));
        approx(normalized_levenshtein(a, b), normalized_levenshtein(b, a));
        assert!((0.0..=1.0).contains(&jaro_winkler(a, b)));
    }
    approx(jaro("flaw", "lawn"), 0.8333333333333334);
}
#[test]
fn basename_cases() {
    assert_eq!(basename("a/b/c.rs"), "c.rs");
    assert_eq!(basename("c.rs"), "c.rs");
    assert_eq!(basename(""), "");
    assert_eq!(basename("/"), "");
    assert_eq!(basename("a/b/"), "");
}
#[test]
fn mistyped_and_unknown() {
    assert!(handle_op("similarity", &json!({"a":1,"b":"x"})).is_err());
    assert!(handle_op("similarity", &json!({"a":"x"})).is_err());
    assert!(handle_op("similarity", &json!({"a":null,"b":"x"})).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn unbounded_strings_rejected() {
    let big = "a".repeat(4097);
    assert!(handle_op("similarity", &json!({"a":big,"b":"a"})).is_err());
    let ok = "a".repeat(4096);
    assert!(handle_op("similarity", &json!({"a":ok,"b":"a"})).is_ok());
}
