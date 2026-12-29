use ref_truth_store::{content_id, FileTruthStore};
use serde_json::json;
use std::io::Write;
fn host() -> (
    std::sync::Arc<organelle_host::Host>,
    organelle_host::CallContext,
) {
    let h = organelle_host::Host::new();
    h.register(ref_truth_store::organelle()).unwrap();
    (
        h,
        organelle_host::CallContext::new("t", vec!["ts.write".to_string()]),
    )
}
#[test]
fn organelle_entity_and_payload_bounds() {
    let (h, ctx) = host();
    for bad in [
        json!({"entity":"","payload":{}}),
        json!({"entity":"x".repeat(257),"payload":{}}),
        json!({"entity":"e","payload":"x".repeat(200_000)}),
    ] {
        assert!(h.call(&ctx, "ts", "upsert", bad).is_err());
    }
    // Explicit null payload and 256-char entity are valid.
    assert!(h
        .call(
            &ctx,
            "ts",
            "upsert",
            json!({"entity":"x".repeat(256),"payload":null})
        )
        .is_ok());
}
#[test]
fn organelle_read_id_must_be_lower_hex64() {
    let (h, ctx) = host();
    for bad in ["", "xyz", &"A".repeat(64), &"0".repeat(63), &"g".repeat(64)] {
        assert!(
            h.call(&ctx, "ts", "read", json!({"id": bad})).is_err(),
            "{bad}"
        );
    }
    let miss = h
        .call(&ctx, "ts", "read", json!({"id": "0".repeat(64)}))
        .unwrap()
        .output;
    assert_eq!(miss["found"], json!(false));
}
#[test]
fn content_id_known_vector() {
    assert_eq!(
        content_id("pt-db", &json!({"claim":"x"})),
        "91e7bb905d3ba24aa66609ca8d26ec51c2925bad55326d3a3a6ee440063748cd"
    );
    assert_ne!(
        content_id("pt-db", &json!(1)),
        content_id("pt-db", &json!(1.0))
    );
}
fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ts29-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[test]
fn file_store_refuses_symlink() {
    let d = tmpdir("symlink");
    let target = d.join("real.jsonl");
    std::fs::write(&target, "").unwrap();
    let link = d.join("link.jsonl");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(FileTruthStore::open(&link).is_err());
    assert!(FileTruthStore::open(&d).is_err());
}
#[test]
fn file_replay_validates_and_dedups() {
    let d = tmpdir("replay");
    let p = d.join("s.jsonl");
    let id = content_id("e", &json!({"a":1}));
    let line = json!({"id":id,"entity":"e","payload":{"a":1}}).to_string();
    std::fs::write(&p, format!("{line}\n{line}\n\n")).unwrap();
    let s = FileTruthStore::open(&p).unwrap();
    assert_eq!(s.len(), 1);
    // Empty entity with self-consistent hash is still rejected on replay.
    let id2 = content_id("", &json!({}));
    let mut f = std::fs::File::create(d.join("bad.jsonl")).unwrap();
    writeln!(f, "{}", json!({"id":id2,"entity":"","payload":{}})).unwrap();
    assert!(FileTruthStore::open(d.join("bad.jsonl")).is_err());
}
#[test]
fn organelle_record_cap() {
    let (h, ctx) = host();
    let mut last_ok = true;
    for i in 0..10_001 {
        last_ok = h
            .call(
                &ctx,
                "ts",
                "upsert",
                json!({"entity":"e","payload":{"i":i}}),
            )
            .is_ok();
    }
    assert!(!last_ok, "10001st distinct record must be refused");
    // Re-upsert of existing content at cap still succeeds (dedup).
    assert!(h
        .call(
            &ctx,
            "ts",
            "upsert",
            json!({"entity":"e","payload":{"i":0}})
        )
        .is_ok());
}
