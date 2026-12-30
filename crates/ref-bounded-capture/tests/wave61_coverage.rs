//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bounded_capture::{capture, handle_op, manifest, verify};
use serde_json::json;

#[test]
fn valid_capture_and_verify_preserved() {
    let o = capture("hello", 32).unwrap();
    assert_eq!(o["captured"], "hello");
    assert_eq!(o["truncated"], false);
    let text = "a".repeat(100) + &"b".repeat(100);
    let o = capture(&text, 64).unwrap();
    assert_eq!(o["captured_chars"], 64);
    assert_eq!(o["omitted_chars"], 158);
    let cap = o["captured"].as_str().unwrap().to_string();
    assert_eq!(verify(&text, &cap, 64).unwrap()["valid"], true);
    assert_eq!(capture("", 32).unwrap()["captured"], "");
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    assert!(handle_op(
        "capture",
        &json!({"text":"hi","max_chars":64,"captured":"x"})
    )
    .is_err());
    assert!(handle_op(
        "verify",
        &json!({"text":"hi","max_chars":64,"captured":"hi","extra":1})
    )
    .is_err());
    // typo'd field was silently ignored before wave61
    assert!(handle_op(
        "capture",
        &json!({"text":"hi","max_chars":64,"max_char":32})
    )
    .is_err());
    for c in &manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}

#[test]
fn unknown_op_is_not_found_before_field_checks() {
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
    let e = handle_op("bogus", &json!(["x"])).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
}

#[test]
fn integral_float_max_chars_accepted() {
    let o = handle_op("capture", &json!({"text":"hi","max_chars":64.0})).unwrap();
    assert_eq!(o["captured"], "hi");
    assert!(handle_op("capture", &json!({"text":"hi","max_chars":64.5})).is_err());
    assert!(handle_op("capture", &json!({"text":"hi","max_chars":1e20})).is_err());
    assert!(handle_op("capture", &json!({"text":"hi","max_chars":-64.0})).is_err());
}

#[test]
fn untruncated_shape_reconciles_head_tail() {
    // truncated output carried head_chars/tail_chars; untruncated omitted
    // them before wave61, so head+tail+omitted could not reconcile
    let o = capture("hello", 32).unwrap();
    assert_eq!(o["head_chars"], 5, "{o}");
    assert_eq!(o["tail_chars"], 0, "{o}");
    assert_eq!(
        o["head_chars"].as_u64().unwrap()
            + o["tail_chars"].as_u64().unwrap()
            + o["omitted_chars"].as_u64().unwrap(),
        o["original_chars"].as_u64().unwrap()
    );
    let o = capture("", 32).unwrap();
    assert_eq!(o["head_chars"], 0);
    assert_eq!(o["tail_chars"], 0);
}

#[test]
fn verify_rejects_cross_op_and_mistyped_fields() {
    // verify without captured, and captured mistyped, must not vacuously pass
    assert!(handle_op("verify", &json!({"text":"hi","max_chars":64})).is_err());
    assert!(handle_op(
        "verify",
        &json!({"text":"hi","max_chars":64,"captured":null})
    )
    .is_err());
    // a capture made at a different bound is not valid at this bound
    let text = "x".repeat(1000);
    let cap64 = capture(&text, 64).unwrap()["captured"]
        .as_str()
        .unwrap()
        .to_string();
    let v = verify(&text, &cap64, 128).unwrap();
    assert_eq!(v["valid"], false);
    assert_eq!(v["within_bound"], true);
    // unknown-field strictness must not break the exact verify path
    let o = handle_op(
        "verify",
        &json!({"text":text,"max_chars":64,"captured":cap64}),
    )
    .unwrap();
    assert_eq!(o["valid"], true);
    // defect anchor: extra field on verify (ignored before wave61)
    assert!(handle_op(
        "verify",
        &json!({"text":"hi","max_chars":64,"captured":"hi","valid":true})
    )
    .is_err());
}
