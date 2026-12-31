use organelle_host::{CallContext, Host, Organelle};
use ref_truth_store::{canonical_json, content_id, validate_record, FileTruthStore};
use serde_json::json;
use std::sync::Arc;

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        content_id("e", &json!({"b": 1, "a": 2})),
        content_id("e", &json!({"a": 2, "b": 1}))
    );
    assert!(validate_record("e", &json!({"claim": "x"})).is_ok());
    let dir = std::env::temp_dir().join(format!("ts93-valid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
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
fn truth_record_deserialize_validates() {
    // Derived Deserialize accepted any id/entity/payload: a
    // record whose id lies about its content, or whose entity
    // is non-canonical, deserialized as if store-issued.
    let payload = json!({"v": 1});
    let good = json!({"id": content_id("e", &payload), "entity": "e", "payload": payload});
    assert!(serde_json::from_value::<ref_truth_store::TruthRecord>(good.clone()).is_ok());
    let mut forged = good.clone();
    forged["id"] = json!("0".repeat(64));
    assert!(
        serde_json::from_value::<ref_truth_store::TruthRecord>(forged).is_err(),
        "id/content mismatch deserialized"
    );
    let bad_entity = json!({"id": content_id(" e", &payload), "entity": " e", "payload": payload});
    assert!(
        serde_json::from_value::<ref_truth_store::TruthRecord>(bad_entity).is_err(),
        "padded entity deserialized"
    );
    // Exact integers beyond 2^53 never collapse into one id.
    assert_ne!(
        content_id("e", &json!(9007199254740993u64)),
        content_id("e", &json!(9007199254740992u64))
    );
}

#[test]
fn zzz_deep_canonical_json_no_stack_overflow() {
    let mut v = json!(1);
    for _ in 0..50_000 {
        v = serde_json::Value::Array(vec![v]);
    }
    let s = canonical_json(&v);
    assert_eq!(s.len(), 100_001);
    assert!(s.starts_with("[[[") && s.ends_with("]]]"));
    std::mem::forget(v); // recursive Drop of the fixture itself
}

#[test]
fn payload_byte_accounting_exact() {
    // Wide numbers: canonical form is ~126k bytes, over the cap.
    let wide = serde_json::Value::Array(vec![json!(u64::MAX); 6000]);
    assert!(
        validate_record("e", &wide).is_err(),
        "wide numbers bypass cap"
    );
    // Narrow numbers: canonical form is ~80k bytes, under the cap.
    let narrow = serde_json::Value::Array(vec![json!(1); 40_000]);
    assert!(
        validate_record("e", &narrow).is_ok(),
        "narrow numbers over-counted"
    );
}

#[test]
fn invisible_entity_and_echoes_bounded() {
    let h = Host::new();
    let o: Arc<dyn Organelle> = ref_truth_store::organelle();
    let ctx = CallContext::new("t", vec!["ts.write".to_string()]);
    for entity in ["e\u{200b}", "\u{feff}e", "e\u{202e}", "e\u{2028}x"] {
        assert!(
            o.handle(
                &ctx,
                &*h,
                "upsert",
                json!({"entity": entity, "payload": {}})
            )
            .is_err(),
            "entity {entity:?} accepted"
        );
    }
    let huge = format!("{}\u{202e}", "x".repeat(5000));
    let e = o.handle(&ctx, &*h, &huge, json!({})).unwrap_err();
    assert!(e.message.len() <= 320, "op echo {}", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let mut input = json!({"id": "0".repeat(64)});
    input[huge.as_str()] = json!(1);
    let e = o.handle(&ctx, &*h, "read", input).unwrap_err();
    assert!(e.message.len() <= 320, "field echo {}", e.message.len());
}

#[test]
fn file_store_permissions_and_record_cap() {
    let dir = std::env::temp_dir().join(format!("ts93-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("truth.jsonl");
    let mut store = FileTruthStore::open(&path).unwrap();
    store.upsert_durable("e", json!({"v": 1})).unwrap();
    drop(store);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "store file world-readable: {mode:o}");
    }
    // Replay of more than the record cap fails closed.
    let big = dir.join("big.jsonl");
    let mut text = String::new();
    for i in 0..10_001 {
        let payload = json!({"i": i});
        let entity = format!("e{i}");
        text.push_str(
            &json!({"id": content_id(&entity, &payload), "entity": entity, "payload": payload})
                .to_string(),
        );
        text.push('\n');
    }
    std::fs::write(&big, text).unwrap();
    assert!(
        FileTruthStore::open(&big).is_err(),
        "unbounded replay accepted"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
