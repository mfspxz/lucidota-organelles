// Wave128: ref-truth-store 23 -> 29. Composition: 1 guard + 5 defect.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::MutationClass;
use ref_truth_store::{content_id, organelle, validate_record, FileTruthStore};
use serde_json::json;
use std::sync::Arc;

struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _caller: &str,
        _trace: &str,
        _codon: &str,
        _op: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        Err(OrganelleError::failed("dummy host"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
}

fn call(
    org: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, OrganelleError> {
    let ctx = CallContext::new("test", vec!["ts.write".to_string()]);
    org.handle(&ctx, &DummyHost, op, input)
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ts128-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn guard_valid_semantics_preserved() {
    // Unicode entity, null payload, -0.0/0.0 identity, file round-trip.
    assert!(validate_record("entité-✓", &json!(null)).is_ok());
    assert_eq!(content_id("e", &json!(-0.0)), content_id("e", &json!(0.0)));
    let dir = tmpdir("guard");
    let path = dir.join("truth.jsonl");
    let mut store = FileTruthStore::open(&path).unwrap();
    let id = store.upsert_durable("e", json!({"v": 1})).unwrap();
    assert_eq!(store.upsert_durable("e", json!({"v": 1})).unwrap(), id);
    drop(store);
    let reopened = FileTruthStore::open(&path).unwrap();
    assert_eq!(reopened.len(), 1);
    assert_eq!(reopened.read(&id).unwrap().payload, json!({"v": 1}));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn extended_invisible_entities_and_echoes_rejected() {
    // Variation selectors, tag chars, Hangul fillers, grapheme
    // joiner and braille blank minted lookalike entities that the
    // narrower invisible set waved through.
    for entity in [
        "e\u{fe0f}",
        "e\u{e0041}",
        "e\u{3164}",
        "e\u{2800}",
        "e\u{34f}",
        "\u{115f}e",
        "e\u{ffa0}",
        "e\u{17b4}",
    ] {
        assert!(
            validate_record(entity, &json!({})).is_err(),
            "entity {entity:?} accepted"
        );
    }
    let org = organelle();
    let err = call(
        &org,
        "upsert",
        json!({"entity": "e", "payload": {}, "x\u{fe0f}\u{3164}": 1}),
    )
    .unwrap_err();
    assert!(
        !err.message.contains('\u{fe0f}') && !err.message.contains('\u{3164}'),
        "echo leaked invisibles: {}",
        err.message
    );
}

#[test]
fn missing_mistyped_and_empty_fields_distinct() {
    let org = organelle();
    let missing = call(&org, "upsert", json!({"payload": {}})).unwrap_err();
    let mistyped = call(&org, "upsert", json!({"entity": 42, "payload": {}})).unwrap_err();
    let empty = call(&org, "upsert", json!({"entity": "", "payload": {}})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    assert_ne!(missing.message, mistyped.message);
    assert_ne!(empty.message, missing.message);
    assert_ne!(empty.message, mistyped.message);
    // Payload is required but may be null; missing is its own error.
    let no_payload = call(&org, "upsert", json!({"entity": "e"})).unwrap_err();
    assert!(
        no_payload.message.contains("missing"),
        "{}",
        no_payload.message
    );
    assert!(call(&org, "upsert", json!({"entity": "e", "payload": null})).is_ok());
    // Read id: missing vs mistyped vs malformed are distinct.
    let m = call(&org, "read", json!({})).unwrap_err();
    let t = call(&org, "read", json!({"id": 42})).unwrap_err();
    let bad = call(&org, "read", json!({"id": "XYZ"})).unwrap_err();
    assert!(m.message.contains("missing"), "{}", m.message);
    assert!(t.message.contains("mistyped"), "{}", t.message);
    assert_ne!(bad.message, m.message);
    assert_ne!(bad.message, t.message);
}

#[test]
fn manifest_read_contract_explicitly_read_only() {
    let org = organelle();
    let m = org.manifest();
    let read = m.contracts.iter().find(|c| c.op == "read").unwrap();
    assert_eq!(
        read.mutation_class,
        Some(MutationClass::ReadOnly),
        "read contract mutation_class undeclared"
    );
    let upsert = m.contracts.iter().find(|c| c.op == "upsert").unwrap();
    assert_eq!(upsert.mutation_class, Some(MutationClass::Write));
    assert_eq!(upsert.input_schema["additionalProperties"], json!(false));
    assert_eq!(read.input_schema["additionalProperties"], json!(false));
}

#[test]
fn file_store_canonical_lines_and_append_after_unterminated() {
    let dir = tmpdir("canon");
    let path = dir.join("truth.jsonl");
    // A valid final line without trailing newline (torn-append
    // shape) must not merge with the next appended record.
    let payload = json!({"v": 1});
    let rec = json!({"id": content_id("e", &payload), "entity": "e", "payload": payload});
    std::fs::write(&path, rec.to_string()).unwrap();
    let mut store = FileTruthStore::open(&path).unwrap();
    assert_eq!(store.len(), 1);
    store.upsert_durable("e", json!({"v": 2})).unwrap();
    drop(store);
    let reopened = FileTruthStore::open(&path).unwrap();
    assert_eq!(reopened.len(), 2, "append merged into unterminated line");
    // CRLF store bytes are non-canonical (blank/duplicate
    // tolerance is pinned wave29 and preserved).
    let line = std::fs::read_to_string(&path).unwrap();
    let first = line.lines().next().unwrap().to_string();
    let p = dir.join("crlf.jsonl");
    std::fs::write(&p, format!("{first}\r\n")).unwrap();
    assert!(
        FileTruthStore::open(&p).is_err(),
        "CRLF store file accepted"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_store_open_tightens_loose_permissions() {
    // Truth records are private by default, but a pre-existing
    // world-readable store stayed loose until the next upsert.
    let dir = tmpdir("perms");
    let path = dir.join("truth.jsonl");
    let payload = json!({"v": 1});
    let rec = json!({"id": content_id("e", &payload), "entity": "e", "payload": payload});
    std::fs::write(&path, format!("{rec}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let store = FileTruthStore::open(&path).unwrap();
        assert_eq!(store.len(), 1);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "loose store not tightened on open: {mode:o}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
