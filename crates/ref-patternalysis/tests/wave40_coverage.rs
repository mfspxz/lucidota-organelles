use ref_patternalysis::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("digest", &json!({"rows":[],"rowz":[]})).is_err());
    assert!(handle_op("lenses", &json!({"lens":1})).is_err());
    // typo'd optional-looking field must not be silently dropped
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":0,"digest":"","modle":"x"})
    )
    .is_err());
    assert!(handle_op(
        "retry_policy",
        &json!({"attempt":0,"status":429,"attemp":1})
    )
    .is_err());
    for inp in [json!([]), json!("x"), json!(null), json!(7)] {
        assert!(handle_op("digest", &inp).is_err(), "{inp}");
        assert!(handle_op("lenses", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert_eq!(
        handle_op("Digest", &json!({"rows":[]})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn caps_enforced() {
    let rows: Vec<_> = (0..100_001)
        .map(|_| json!({"file":"f","finding":"x"}))
        .collect();
    assert!(handle_op("digest", &json!({"rows":rows})).is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":1,"digest":big})
    )
    .is_err());
    let big_finding = "y".repeat(1_000_001);
    assert!(handle_op(
        "digest",
        &json!({"rows":[{"file":"f","finding":big_finding}]})
    )
    .is_err());
}
#[test]
fn blank_or_padded_file_and_blank_finding_rejected() {
    for row in [
        json!({"file":" ","finding":"x"}),
        json!({"file":" src/a.rs","finding":"x"}),
        json!({"file":"src/a.rs ","finding":"x"}),
        json!({"file":"src/a.rs","finding":""}),
        json!({"file":"src/a.rs","finding":"  \n "}),
    ] {
        assert!(handle_op("digest", &json!({"rows":[row]})).is_err());
    }
}
#[test]
fn payload_whitespace_digest_rejected_when_real() {
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":2,"digest":"  \n"})
    )
    .is_err());
    // real_count=0 with empty digest stays valid
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":0,"digest":""})
    )
    .is_ok());
}
#[test]
fn row_extra_fields_pass_through() {
    // audit rows carry extra fields; they must not break digest
    let o = handle_op(
        "digest",
        &json!({"rows":[
        {"file":"src/a.rs","finding":"bad","severity":"ROT","line":12},
        {"file":"BOOKS/x.md","finding":"noise","severity":"WHIFF"}]}),
    )
    .unwrap();
    assert_eq!(o["real_count"], json!(1));
    assert_eq!(o["digest"], json!("src/a.rs: bad"));
}
