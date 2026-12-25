//! External consumer: durable store survives restart; CLI binary wired.
use ref_truth_store::FileTruthStore;
use serde_json::json;

#[test]
fn durable_restart_and_corruption_fail_closed() {
    let dir = std::env::temp_dir().join(format!("truth-store-test-{}", std::process::id()));
    let path = dir.join("truth.jsonl");
    let id = {
        let mut s = FileTruthStore::open(&path).unwrap();
        let id = s
            .upsert_durable("pt-db", json!({"valence": "proven"}))
            .unwrap();
        assert_eq!(
            s.upsert_durable("pt-db", json!({"valence": "proven"}))
                .unwrap(),
            id
        );
        assert_eq!(s.len(), 1);
        id
    };
    let s = FileTruthStore::open(&path).unwrap();
    assert_eq!(s.read(&id).unwrap().payload, json!({"valence": "proven"}));
    // Tampered line: open refuses, truth never silently dropped.
    std::fs::write(&path, "{\"id\":\"00\",\"entity\":\"x\",\"payload\":{}}\n").unwrap();
    assert!(FileTruthStore::open(&path).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn cli_binary_consumer() {
    let dir = std::env::temp_dir().join(format!("truth-store-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    let bin = env!("CARGO_BIN_EXE_truth-store");
    let out = std::process::Command::new(bin)
        .arg(&path)
        .args(["upsert", "e1", "{\"a\":1}"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let id = String::from_utf8(out.stdout).unwrap().trim().to_string();
    let out = std::process::Command::new(bin)
        .arg(&path)
        .args(["read", &id])
        .output()
        .unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().contains("\"a\":1"));
    std::fs::remove_dir_all(&dir).ok();
}
