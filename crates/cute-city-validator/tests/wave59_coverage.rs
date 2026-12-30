use cute_city_validator::organelle::{handle_op, manifest};
use cute_city_validator::{receipt_chain_digest, validate};
use serde_json::json;
use std::time::Instant;

#[test]
fn valid_semantics_preserved() {
    // Empty dataset and absent tables keep validating clean.
    assert!(
        validate(&json!({})).is_empty(),
        "{:?}",
        validate(&json!({}))
    );
    assert!(validate(&json!({"memberships": []})).is_empty());
    let o = handle_op("canonical_json", &json!({"value": {"b": 1, "a": 2}})).unwrap();
    assert_eq!(o["canonical"], json!("{\"a\":2,\"b\":1}"));
    // Receipt digest over a partial receipt (existing behaviour) and
    // over a full receipt carrying its signature field.
    let d = handle_op("receipt_digest", &json!({"receipt": {"id": "r1"}})).unwrap();
    assert_eq!(d["digest"].as_str().unwrap().len(), 64);
    let d2 = handle_op(
        "receipt_digest",
        &json!({"receipt": {"id": "r1", "signature": "a".repeat(128)}}),
    )
    .unwrap();
    assert_eq!(d["digest"], d2["digest"]);
    // A 900k plain string is within the input byte bound.
    let big = "x".repeat(900_000);
    assert!(handle_op("canonical_json", &json!({"value": big})).is_ok());
    // Non-empty chain digest is deterministic.
    let chain = vec![json!({"id": "r1"}), json!({"id": "r2"})];
    assert_eq!(receipt_chain_digest(&chain), receipt_chain_digest(&chain));
    assert_eq!(receipt_chain_digest(&chain).len(), 64);
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    for (op, input) in [
        ("validate", json!({"dataset": {}, "strict": true})),
        ("canonical_json", json!({"value": 1, "pretty": true})),
        (
            "receipt_digest",
            json!({"receipt": {"id": "r1"}, "algo": "sha256"}),
        ),
        // Typo'd receipt field must not silently digest as null.
        ("receipt_digest", json!({"receipt": {"idd": "r1"}})),
        (
            "receipt_digest",
            json!({"receipt": {"id": "r1", "issuedby": "p"}}),
        ),
    ] {
        assert!(handle_op(op, &input).is_err(), "{op} {input}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "op {}",
            c["op"]
        );
        assert!(
            c["input_schema"]["properties"].is_object(),
            "op {}",
            c["op"]
        );
    }
}

#[test]
fn unknown_dataset_table_rejected() {
    // A typo'd table name was silently ignored: the dataset validated
    // clean while its memberships were never checked.
    for ds in [
        json!({"membership": [{"id": "m1"}]}),
        json!({"receipt": []}),
        json!({"memberships": [], "meta": {}}),
    ] {
        let e = validate(&ds);
        assert!(
            e.iter().any(|s| s.contains("DATASET_MALFORMED")),
            "{ds}: {e:?}"
        );
        let o = handle_op("validate", &json!({"dataset": ds})).unwrap();
        assert_eq!(o["valid"], json!(false));
    }
}

#[test]
fn empty_chain_digest_does_not_panic() {
    // Direct API panicked on an empty chain. Empty chain digest is
    // defined as sha256 of the empty input.
    assert_eq!(
        receipt_chain_digest(&[]),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn input_bounds_count_escaped_bytes() {
    // 600k quote chars counted as 600k input bytes but serialize to
    // 1.2M canonical bytes, bypassing the 1M bound.
    let quotes = "\"".repeat(600_000);
    assert!(handle_op("canonical_json", &json!({"value": quotes})).is_err());
    // Control chars escape to 6 bytes each in canonical form.
    let controls = "\u{1}".repeat(200_000);
    assert!(handle_op("canonical_json", &json!({"value": controls})).is_err());
    // Escaped key bytes count too.
    let mut obj = serde_json::Map::new();
    obj.insert("\"".repeat(600_000), json!(1));
    assert!(handle_op("canonical_json", &json!({"value": obj})).is_err());
}

#[test]
fn receipt_chain_check_not_quadratic() {
    // 30k signed receipts in one chain, inside the organelle input
    // bounds, took quadratic time in the chain check (linear scans
    // of the children list per receipt).
    let mut receipts = Vec::with_capacity(30_000);
    for i in 0..30_000 {
        receipts.push(json!({
            "id": format!("r{i}"),
            "signature": "x",
            "prev_receipt": if i == 0 { json!(null) } else { json!(format!("r{}", i - 1)) },
        }));
    }
    let ds = json!({"receipts": receipts});
    let t0 = Instant::now();
    let errors = validate(&ds);
    let elapsed = t0.elapsed();
    // Every receipt is missing signing fields; the chain itself is
    // well-formed, so no chain-link violations.
    assert!(
        !errors
            .iter()
            .any(|s| s.contains("RECEIPT_CHAIN_LINK_BROKEN")),
        "{:?}",
        &errors[..errors.len().min(3)]
    );
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "validate over 30k-receipt chain took {elapsed:?}"
    );
}
