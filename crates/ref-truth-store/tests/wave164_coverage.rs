// Wave164: ref-truth-store 29 -> 35. Composition: 1 guard + 5 defect.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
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
    let dir = std::env::temp_dir().join(format!("ts164-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn guard_valid_semantics_preserved() {
    assert!(validate_record("entité-✓", &json!(null)).is_ok());
    let org = organelle();
    let out = call(&org, "upsert", json!({"entity": "e", "payload": {"v": 1}})).unwrap();
    let id = out["id"].as_str().unwrap().to_string();
    let read = call(&org, "read", json!({"id": id})).unwrap();
    assert_eq!(read["found"], json!(true));
    assert_eq!(read["payload"], json!({"v": 1}));
    // Null payload is present content, distinct from missing.
    assert!(call(&org, "upsert", json!({"entity": "e", "payload": null})).is_ok());
}

#[test]
fn extended_invisible_entities_and_echoes_rejected() {
    for entity in ["e\u{e0100}", "e\u{e01ef}", "\u{e0100}e"] {
        assert!(
            validate_record(entity, &json!({})).is_err(),
            "entity {entity:?} accepted"
        );
    }
    let org = organelle();
    let err = call(
        &org,
        "upsert",
        json!({"entity": "e", "payload": {}, "x\u{e0100}": 1}),
    )
    .unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}'),
        "echo leaked invisible: {}",
        err.message
    );
    let m = org.manifest();
    assert!(
        m.description.contains("strict")
            || m.contracts.iter().any(|c| c.description.contains("strict")),
        "manifest does not declare strict handling: {}",
        m.description
    );
}

#[test]
fn field_shapes_named_missing_null_mistyped() {
    let org = organelle();
    for (input, needle) in [
        (json!(null), "null"),
        (json!([1]), "array"),
        (json!("x"), "string"),
    ] {
        let e = call(&org, "upsert", input).unwrap_err();
        assert!(
            e.message.contains(needle),
            "error does not name shape: {}",
            e.message
        );
    }
    let missing = call(&org, "upsert", json!({"payload": {}})).unwrap_err();
    let null = call(&org, "upsert", json!({"entity": null, "payload": {}})).unwrap_err();
    let mistyped = call(&org, "upsert", json!({"entity": 42, "payload": {}})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    assert_ne!(missing.message, null.message);
    assert_ne!(null.message, mistyped.message);
    let null_id = call(&org, "read", json!({"id": null})).unwrap_err();
    assert!(null_id.message.contains("null"), "{}", null_id.message);
    // Unknown-field errors name field + value shape.
    let e = call(&org, "read", json!({"id": "0".repeat(64), "note": [1]})).unwrap_err();
    assert!(
        e.message.contains("note") && e.message.contains("array"),
        "{}",
        e.message
    );
}

#[test]
fn file_replay_requires_canonical_lines() {
    // Replay accepted any JSON spelling of a record: padded,
    // reordered, duplicate-key and float-respelled lines verified
    // as if store-written, forking the on-disk canonical form.
    let dir = tmpdir("canon");
    let payload = json!({"v": 1});
    let id = content_id("e", &payload);
    let canonical = json!({"id": id, "entity": "e", "payload": payload}).to_string();
    for (tag, line) in [
        ("padded", format!(" {canonical} ")),
        (
            "reordered",
            format!(r#"{{"entity":"e","id":"{id}","payload":{{"v":1}}}}"#),
        ),
        (
            "dupkey",
            format!(r#"{{"id":"{id}","entity":"e","entity":"e","payload":{{"v":1}}}}"#),
        ),
        (
            "duppayload",
            format!(
                r#"{{"id":"{}","entity":"e","payload":{{"v":1,"v":1}}}}"#,
                content_id("e", &json!({"v": 1}))
            ),
        ),
    ] {
        let path = dir.join(format!("{tag}.jsonl"));
        std::fs::write(&path, format!("{line}\n")).unwrap();
        assert!(
            FileTruthStore::open(&path).is_err(),
            "{tag} non-canonical line replayed"
        );
    }
    // The canonical line itself still replays (blank/duplicate
    // tolerance is the wave29 pin and stays).
    let path = dir.join("ok.jsonl");
    std::fs::write(&path, format!("{canonical}\n\n{canonical}\n")).unwrap();
    assert_eq!(FileTruthStore::open(&path).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn durable_append_detects_external_replacement() {
    // If the store file was deleted/replaced/truncated behind the
    // open handle, the next append recreated a file holding only
    // the new record: reopening silently lost every prior record.
    let dir = tmpdir("replace");
    let path = dir.join("truth.jsonl");
    let mut store = FileTruthStore::open(&path).unwrap();
    store.upsert_durable("e", json!({"v": 1})).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(
        store.upsert_durable("e", json!({"v": 2})).is_err(),
        "append after external deletion succeeded"
    );
    // Truncation to empty is the same loss.
    let path2 = dir.join("truth2.jsonl");
    let mut store2 = FileTruthStore::open(&path2).unwrap();
    store2.upsert_durable("e", json!({"v": 1})).unwrap();
    std::fs::write(&path2, "").unwrap();
    assert!(
        store2.upsert_durable("e", json!({"v": 2})).is_err(),
        "append after external truncation succeeded"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_shapes_and_ids_strict() {
    // CLI read accepted any id spelling as "not found", by-entity
    // blank/padded entities as empty, and payload duplicate keys
    // last-wins; error echoes carried the raw argument verbatim.
    let dir = tmpdir("cli");
    let path = dir.join("t.jsonl");
    let bin = env!("CARGO_BIN_EXE_truth-store");
    let run = |args: &[&str]| {
        std::process::Command::new(bin)
            .arg(&path)
            .args(args)
            .output()
            .unwrap()
    };
    let ok = run(&["upsert", "e1", "{\"a\":1}"]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    for args in [
        vec!["read", "XYZ"],
        vec!["read", &"A".repeat(64)],
        vec!["by-entity", " e1"],
        vec!["by-entity", "e1\u{e0100}"],
        vec!["upsert", "e1", "{\"a\":1,\"a\":2}"],
        vec!["upsert", "e1\u{e0100}", "{\"a\":1}"],
    ] {
        let out = run(&args);
        assert!(!out.status.success(), "cli {args:?} accepted");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !stderr.contains('\u{e0100}'),
            "cli echo leaked invisible: {stderr}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
