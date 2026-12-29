//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_bounded_capture::{capture, handle_op, sha, verify};
use serde_json::json;

#[test]
fn exact_capture_and_digest() {
    assert_eq!(
        sha("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let text = "a".repeat(100) + &"b".repeat(100);
    let o = capture(&text, 64).unwrap();
    assert_eq!(
        o["captured"],
        format!("{}[158 omitted 5e8fce75]{}", "a".repeat(21), "b".repeat(21))
    );
    assert_eq!(o["captured_chars"], 64);
    assert_eq!(o["omitted_chars"], 158);
    assert_eq!(o["head_chars"], 21);
    assert_eq!(o["tail_chars"], 21);
    assert_eq!(
        o["sha256"],
        "5e8fce757305cffe37be059898fa572dc7e198bb8c8eb727bb3af18539140e43"
    );
}

#[test]
fn text_length_bounded() {
    let big = "a".repeat(1_000_001);
    assert!(capture(&big, 64).is_err());
    assert!(handle_op("capture", &json!({"text": big, "max_chars": 64})).is_err());
    // at-cap text still works
    assert!(capture(&"a".repeat(1_000_000), 64).is_ok());
}

#[test]
fn max_chars_bounded() {
    assert!(capture("hi", 1_000_001).is_err());
    assert!(capture("hi", usize::MAX).is_err());
    assert!(handle_op(
        "capture",
        &json!({"text": "hi", "max_chars": 18446744073709551615u64})
    )
    .is_err());
    assert!(capture("hi", 1_000_000).is_ok());
}

#[test]
fn non_object_and_mistyped_rejected() {
    assert!(handle_op("capture", &json!(["x"])).is_err());
    assert!(handle_op("capture", &json!("x")).is_err());
    assert!(handle_op("capture", &json!({"text": "hi", "max_chars": 64.5})).is_err());
    assert!(handle_op("capture", &json!({"text": "hi", "max_chars": "64"})).is_err());
    assert!(handle_op("capture", &json!({"text": "hi", "max_chars": true})).is_err());
    assert!(handle_op("capture", &json!({"text": 42, "max_chars": 64})).is_err());
}

#[test]
fn verify_bounds_and_exact() {
    let text = "x".repeat(1000);
    let o = capture(&text, 64).unwrap();
    let cap = o["captured"].as_str().unwrap().to_string();
    let v = verify(&text, &cap, 64).unwrap();
    assert_eq!(v["valid"], true);
    assert_eq!(v["within_bound"], true);
    assert!(verify(&text, &"y".repeat(1_000_001), 64).is_err());
    assert!(verify(&"x".repeat(1_000_001), &cap, 64).is_err());
}

#[test]
fn minimum_bound_exact() {
    let o = capture(&"a".repeat(1000), 32).unwrap();
    assert_eq!(o["captured_chars"], 32);
    assert_eq!(o["omitted_chars"], 990);
    assert!(capture(&"a".repeat(1000), 31).is_err());
    // unicode scalars counted, not bytes
    let o = capture(&"\u{1f980}".repeat(100), 32).unwrap();
    assert_eq!(o["original_chars"], 100);
    assert!(o["captured_chars"].as_u64().unwrap() <= 32);
}
