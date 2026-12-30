use organelle_host::{CallContext, Host, Organelle};
use ref_truth_store::{canonical_json, content_id, organelle, validate_record, FileTruthStore};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    call_on(&organelle(), op, input)
}
fn call_on(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(
        &CallContext::new("t", vec!["ts.write".to_string()]),
        &*h,
        op,
        input,
    )
}

#[test]
fn valid_semantics_preserved() {
    // Internal-space entity and quoted payload stay valid; round-trip exact.
    let o = organelle();
    let out = call_on(
        &o,
        "upsert",
        json!({"entity": "my entity", "payload": {"claim": "say \"hi\"", "n": 1}}),
    )
    .unwrap();
    let id = out["id"].as_str().unwrap().to_string();
    let rec = call_on(&o, "read", json!({"id": id})).unwrap();
    assert_eq!(rec["found"], json!(true));
    assert_eq!(rec["entity"], json!("my entity"));
    assert_eq!(rec["payload"]["claim"], json!("say \"hi\""));
    assert!(validate_record("my entity", &json!({"a": [1, true, null]})).is_ok());
    assert!(validate_record("e", &json!(null)).is_ok());
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    for (op, input) in [
        ("upsert", json!({"entity": "e", "payload": {}, "note": "x"})),
        (
            "upsert",
            json!({"entity": "e", "payload": {}, "id": "0".repeat(64)}),
        ),
        ("read", json!({"id": "0".repeat(64), "entity": "e"})),
    ] {
        assert!(call(op, input.clone()).is_err(), "{op} {input}");
    }
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {} schema must be closed",
            c.op
        );
    }
    let upsert = m.contracts.iter().find(|c| c.op == "upsert").unwrap();
    assert_eq!(
        upsert.input_schema["properties"]["entity"]["maxLength"],
        json!(256)
    );
    let read = m.contracts.iter().find(|c| c.op == "read").unwrap();
    assert_eq!(
        read.input_schema["properties"]["id"]["pattern"],
        json!("^[0-9a-f]{64}$")
    );
}

#[test]
fn padded_blank_control_entities_rejected() {
    for bad in [" e", "e ", "   ", "e\nx", "e\tx", "e\u{0}x", "\u{7f}"] {
        assert!(validate_record(bad, &json!({})).is_err(), "{bad:?}");
        assert!(
            call("upsert", json!({"entity": bad, "payload": {}})).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn escaped_payload_bytes_counted_against_cap() {
    // 60k quote chars: raw length 60_002 under the 100_000 cap, but the
    // canonical escaped form is ~120k bytes and must be refused.
    let payload = json!("\"".repeat(60_000));
    assert!(validate_record("e", &payload).is_err());
    assert!(call("upsert", json!({"entity": "e", "payload": payload})).is_err());
    // 40k quotes escape to ~80k canonical bytes: still valid.
    assert!(validate_record("e", &json!("\"".repeat(40_000))).is_ok());
    // Control chars escape to \u00XX (6 bytes each) in canonical form.
    assert!(validate_record("e", &json!("\u{1}".repeat(20_000))).is_err());
}

#[test]
fn file_replay_unknown_record_field_rejected() {
    let d = std::env::temp_dir().join(format!("ts60-unknown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("s.jsonl");
    let id = content_id("e", &json!({"a": 1}));
    // Self-consistent id, but an extra field the store never wrote:
    // silently dropping it on replay hides tampering/annotation.
    let line = json!({"id": id, "entity": "e", "payload": {"a": 1}, "note": "injected"});
    std::fs::write(&p, format!("{line}\n")).unwrap();
    assert!(FileTruthStore::open(&p).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn negative_zero_has_same_content_id_as_zero() {
    assert_eq!(canonical_json(&json!({"x": -0.0})), "{\"x\":0.0}");
    assert_eq!(
        content_id("e", &json!(-0.0)),
        content_id("e", &json!(0.0)),
        "-0.0 and 0.0 are the same number; content identity must not split"
    );
    // Distinct numbers stay distinct.
    assert_ne!(content_id("e", &json!(1)), content_id("e", &json!(1.0)));
}
