//! Spec §5 T1–T18 (T15 golden vector lives in lib tests).
//! Harness: production composition (Mcp13) + real REST surface on
//! loopback; consumer calls go over HTTP with Bearer grants minted
//! by the consumer mint path. Restart = shutdown + drop + rebuild
//! over the same durable logs. Kill -9 against the shipped bins is
//! the operator transcript (spec §6), not this harness.

use e2e_consumer::{
    anchor_from_log, append, call_raw, load_verified_chain, mint, verify_claim, Claim,
};
use organelle_composition::{build_production_host, EvidenceStore, ProductionConfig, Profile};
use organelle_host::CallVerdict;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const KEY: [u8; 32] = [7u8; 32];
static CTR: AtomicU64 = AtomicU64::new(0);

fn root(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "e2e-consumer-{}-{}-{tag}",
        std::process::id(),
        CTR.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn config(dir: &Path) -> ProductionConfig {
    ProductionConfig {
        grant_key: Some(KEY),
        profile: Profile::Mcp13,
        outbox_dir: dir.join("outbox").to_string_lossy().into_owned(),
        cas_dir: dir.join("cas").to_string_lossy().into_owned(),
        write_roots: vec![dir.to_path_buf()],
        egress_allowlist: vec![],
        receipt_log_path: dir.join("receipts.log"),
        effect_log_path: dir.join("effects.log"),
        replay_log_path: dir.join("replay.log"),
        allow_unreconciled_effects: false,
        pl_ledger_path: None,
        wreck_seal_key: None,
        vc_trust: None,
        provisioning: organelle_composition::Provisioning::default(),
        evidence_store: EvidenceStore::Empty,
    }
}

struct Server {
    base: String,
    handle: surface_rest::RestHandle,
    host: Arc<organelle_host::Host>,
}

fn start(dir: &Path) -> Server {
    let host = build_production_host(config(dir)).unwrap();
    assert!(host.durable_replay_enabled(), "F2 replay store wired");
    let handle = surface_rest::spawn(host.clone(), 0).unwrap();
    Server {
        base: handle.base_url(),
        handle,
        host,
    }
}

impl Server {
    fn stop(self) {
        self.handle.shutdown();
        drop(self.host);
        // Let connection threads release host clones (log flocks).
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

fn grant(caller: &str, codon: &str, caps: &[&str], ttl: u64, single: bool) -> String {
    mint(
        KEY,
        caller,
        codon,
        caps.iter().map(|s| s.to_string()).collect(),
        ttl,
        single,
    )
}

fn la_grant(single: bool) -> String {
    grant("alice", "la", &["ledger.write"], 300, single)
}

fn ledger(dir: &Path) -> String {
    dir.join("ledger.jsonl").to_string_lossy().into_owned()
}

fn ok_append(srv: &Server, dir: &Path, g: &str, idem: &str) -> serde_json::Value {
    let (status, body) = append(
        &srv.base,
        Some(g),
        "alice",
        &ledger(dir),
        serde_json::json!({"v": idem}),
        Some(idem),
    )
    .unwrap();
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], serde_json::json!(true), "{body}");
    body
}

#[test]
fn t1_happy_append_and_offline_verify() {
    let dir = root("t1");
    let srv = start(&dir);
    let body = ok_append(&srv, &dir, &la_grant(true), "t1-key");
    let receipt = body["receipt"].as_str().unwrap().to_string();
    let entry_hash = body["output"]["entry_hash"].as_str().unwrap().to_string();
    let ledger_path = dir.join("ledger.jsonl");
    let claim = Claim {
        receipt_id: &receipt,
        caller: Some("alice"),
        codon: Some("la"),
        op: Some("append"),
        verdict: Some(CallVerdict::Ok),
        capability: Some("ledger.write"),
        ledger: Some((&ledger_path, &entry_hash, Some("t1-key"))),
        anchor: None,
    };
    verify_claim(&dir.join("receipts.log"), &claim).unwrap();
    // Negative control: mutate the ledger line -> verify fails.
    let mut text = std::fs::read_to_string(&ledger_path).unwrap();
    text = text.replace("\"t1-key\"", "\"t1-kez\"");
    std::fs::write(&ledger_path, text).unwrap();
    assert!(verify_claim(&dir.join("receipts.log"), &claim).is_err());
    srv.stop();
}

#[test]
fn t2_no_grant_denied_receipted_no_write() {
    let dir = root("t2");
    let srv = start(&dir);
    let (status, body) = append(
        &srv.base,
        None,
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 1}),
        Some("t2"),
    )
    .unwrap();
    assert_ne!(status, 200);
    assert!(!body["receipt"].as_str().unwrap().is_empty(), "{body}");
    assert!(!dir.join("ledger.jsonl").exists());
    srv.stop();
}

#[test]
fn t3_wrong_audience_denied_kv_control_succeeds() {
    let dir = root("t3");
    let srv = start(&dir);
    let kv_grant = grant("alice", "kv", &["kv.write", "ledger.write"], 300, false);
    let (status, body) = append(
        &srv.base,
        Some(&kv_grant),
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 1}),
        Some("t3"),
    )
    .unwrap();
    assert_ne!(status, 200, "{body}");
    assert!(!body["receipt"].as_str().unwrap().is_empty());
    // Same grant to its own audience succeeds: audience, not validity.
    let (status, body) = call_raw(
        &srv.base,
        Some(&kv_grant),
        "alice",
        "kv",
        "put",
        serde_json::json!({"key": "k", "value": 1}),
    )
    .unwrap();
    assert_eq!(status, 200, "{body}");
    srv.stop();
}

#[test]
fn t4_missing_cap_denied_with_cap_control() {
    let dir = root("t4");
    let srv = start(&dir);
    let no_cap = grant("alice", "la", &[], 300, true);
    let (status, body) = append(
        &srv.base,
        Some(&no_cap),
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 1}),
        Some("t4"),
    )
    .unwrap();
    assert_ne!(status, 200, "{body}");
    assert!(!body["receipt"].as_str().unwrap().is_empty());
    ok_append(&srv, &dir, &la_grant(true), "t4-ok");
    srv.stop();
}

#[test]
fn t5_single_use_replay_denied_multi_use_control() {
    let dir = root("t5");
    let srv = start(&dir);
    let g = la_grant(true);
    ok_append(&srv, &dir, &g, "t5-a");
    let (status, body) = append(
        &srv.base,
        Some(&g),
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 2}),
        Some("t5-b"),
    )
    .unwrap();
    assert_ne!(status, 200, "{body}");
    assert_eq!(
        std::fs::read_to_string(dir.join("ledger.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    let multi = la_grant(false);
    ok_append(&srv, &dir, &multi, "t5-c");
    ok_append(&srv, &dir, &multi, "t5-d");
    srv.stop();
}

#[test]
fn t6_replay_after_restart_denied_f2() {
    let dir = root("t6");
    let g = la_grant(true);
    {
        let srv = start(&dir);
        ok_append(&srv, &dir, &g, "t6");
        srv.stop();
    }
    let srv = start(&dir);
    let (status, body) = append(
        &srv.base,
        Some(&g),
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 2}),
        Some("t6-b"),
    )
    .unwrap();
    assert_ne!(status, 200, "spent grant must stay spent: {body}");
    srv.stop();
}

#[test]
fn t7_expired_grant_denied() {
    let dir = root("t7");
    let srv = start(&dir);
    let expired = grant("alice", "la", &["ledger.write"], 0, true);
    let (status, body) = append(
        &srv.base,
        Some(&expired),
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 1}),
        Some("t7"),
    )
    .unwrap();
    assert_ne!(status, 200, "{body}");
    assert!(!body["receipt"].as_str().unwrap().is_empty());
    ok_append(&srv, &dir, &la_grant(true), "t7-ok");
    srv.stop();
}

#[test]
fn t8_path_escape_denied_in_root_control() {
    let dir = root("t8");
    let srv = start(&dir);
    for bad in [
        dir.join("../escape.jsonl").to_string_lossy().into_owned(),
        "/tmp/e2e-outside-roots.jsonl".to_string(),
    ] {
        let (status, body) = append(
            &srv.base,
            Some(&la_grant(true)),
            "alice",
            &bad,
            serde_json::json!({"v": 1}),
            Some("t8"),
        )
        .unwrap();
        assert_ne!(status, 200, "{bad}: {body}");
        assert!(!body["receipt"].as_str().unwrap().is_empty());
    }
    assert!(!Path::new("/tmp/e2e-outside-roots.jsonl").exists());
    ok_append(&srv, &dir, &la_grant(true), "t8-ok");
    srv.stop();
}

#[test]
fn t9_idempotent_retry_one_line() {
    let dir = root("t9");
    let srv = start(&dir);
    let first = ok_append(&srv, &dir, &la_grant(true), "t9-key");
    let retry = ok_append(&srv, &dir, &la_grant(true), "t9-key");
    assert_eq!(retry["output"]["duplicate"], serde_json::json!(true));
    assert_eq!(retry["output"]["entry_hash"], first["output"]["entry_hash"]);
    ok_append(&srv, &dir, &la_grant(true), "t9-other");
    assert_eq!(
        std::fs::read_to_string(dir.join("ledger.jsonl"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    srv.stop();
}

#[test]
fn t10_restart_verify_and_anchor_truncation_control() {
    let dir = root("t10");
    let (receipt, entry_hash) = {
        let srv = start(&dir);
        let body = ok_append(&srv, &dir, &la_grant(true), "t10");
        let r = (
            body["receipt"].as_str().unwrap().to_string(),
            body["output"]["entry_hash"].as_str().unwrap().to_string(),
        );
        srv.stop();
        r
    };
    let anchor = anchor_from_log(&dir.join("receipts.log")).unwrap();
    let ledger_path = dir.join("ledger.jsonl");
    let claim = Claim {
        receipt_id: &receipt,
        verdict: Some(CallVerdict::Ok),
        ledger: Some((&ledger_path, &entry_hash, Some("t10"))),
        anchor: Some(&anchor),
        ..Default::default()
    };
    verify_claim(&dir.join("receipts.log"), &claim).unwrap();
    // Negative control: truncate the log tail below the anchor.
    let bytes = std::fs::read(dir.join("receipts.log")).unwrap();
    let truncated = dir.join("truncated.log");
    std::fs::write(&truncated, &bytes[..bytes.len() / 2]).unwrap();
    assert!(verify_claim(&truncated, &claim).is_err());
    // Restarted host serves over the same logs; chain still verifies.
    let srv = start(&dir);
    ok_append(&srv, &dir, &la_grant(true), "t10-b");
    load_verified_chain(&dir.join("receipts.log")).unwrap();
    srv.stop();
}

#[test]
fn t11_receipt_tamper_detected() {
    let dir = root("t11");
    let srv = start(&dir);
    ok_append(&srv, &dir, &la_grant(true), "t11");
    srv.stop();
    let mut bytes = std::fs::read(dir.join("receipts.log")).unwrap();
    // Flip a byte inside the last record body.
    let i = bytes.len() - 5;
    bytes[i] ^= 0x01;
    let tampered = dir.join("tampered.log");
    std::fs::write(&tampered, &bytes).unwrap();
    assert!(load_verified_chain(&tampered).is_err());
    // Control: untouched log passes.
    load_verified_chain(&dir.join("receipts.log")).unwrap();
}

#[test]
fn t12_chain_splice_detected() {
    let dir = root("t12");
    let srv = start(&dir);
    ok_append(&srv, &dir, &la_grant(true), "t12");
    srv.stop();
    let bytes = std::fs::read(dir.join("receipts.log")).unwrap();
    // Split frames, drop a middle one, reassemble.
    let mut frames = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let len = u64::from_le_bytes(bytes[off + 4..off + 12].try_into().unwrap()) as usize;
        frames.push(&bytes[off..off + 12 + len]);
        off += 12 + len;
    }
    assert!(frames.len() > 3);
    let spliced: Vec<u8> = frames
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 1)
        .flat_map(|(_, f)| f.iter().copied())
        .collect();
    let path = dir.join("spliced.log");
    std::fs::write(&path, spliced).unwrap();
    let err = load_verified_chain(&path).unwrap_err();
    assert!(err.contains("prev") || err.contains("seq"), "{err}");
}

#[test]
fn t13_concurrent_appends_16_chain_verifies() {
    let dir = root("t13");
    let srv = start(&dir);
    let mut handles = Vec::new();
    for i in 0..16 {
        let base = srv.base.clone();
        let ledger = ledger(&dir);
        let g = la_grant(true);
        handles.push(std::thread::spawn(move || {
            append(
                &base,
                Some(&g),
                "alice",
                &ledger,
                serde_json::json!({"v": i}),
                Some(&format!("t13-{i}")),
            )
            .unwrap()
        }));
    }
    for h in handles {
        let (status, body) = h.join().unwrap();
        assert_eq!(status, 200, "{body}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("ledger.jsonl"))
            .unwrap()
            .lines()
            .count(),
        16
    );
    let chain = load_verified_chain(&dir.join("receipts.log")).unwrap();
    assert!(chain.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    srv.stop();
}

#[test]
fn t14_denial_receipts_in_chain() {
    let dir = root("t14");
    let srv = start(&dir);
    let (_, no_grant) = append(
        &srv.base,
        None,
        "alice",
        &ledger(&dir),
        serde_json::json!({"v": 1}),
        Some("t14"),
    )
    .unwrap();
    let receipt = no_grant["receipt"].as_str().unwrap().to_string();
    let claim = Claim {
        receipt_id: &receipt,
        verdict: Some(CallVerdict::Denied),
        ..Default::default()
    };
    verify_claim(&dir.join("receipts.log"), &claim).unwrap();
    srv.stop();
}

#[test]
fn t16_append_onto_host_logs_denied_f6() {
    let dir = root("t16");
    let srv = start(&dir);
    ok_append(&srv, &dir, &la_grant(true), "t16-seed");
    for name in ["receipts.log", "effects.log", "replay.log"] {
        let target = dir.join(name);
        let before = std::fs::read(&target).unwrap();
        let (status, body) = append(
            &srv.base,
            Some(&la_grant(true)),
            "alice",
            &target.to_string_lossy(),
            serde_json::json!({"evil": true}),
            Some("t16-evil"),
        )
        .unwrap();
        assert_ne!(status, 200, "{name}: {body}");
        assert!(!body["receipt"].as_str().unwrap().is_empty());
        // Host legitimately appends its own denial receipt / effect /
        // replay records; the invariant is prefix preservation: the
        // organelle wrote nothing, prior bytes untouched, no evil line.
        let after = std::fs::read(&target).unwrap();
        assert!(after.starts_with(&before), "{name} prefix mutated");
        assert!(
            !String::from_utf8_lossy(&after).contains("\"evil\""),
            "{name} contains organelle-written evil entry"
        );
    }
    ok_append(&srv, &dir, &la_grant(true), "t16-ok");
    srv.stop();
}

#[test]
fn t17_concurrent_same_idempotency_key_one_line() {
    let dir = root("t17");
    let srv = start(&dir);
    let mut handles = Vec::new();
    for _ in 0..16 {
        let base = srv.base.clone();
        let ledger = ledger(&dir);
        let g = la_grant(true);
        handles.push(std::thread::spawn(move || {
            append(
                &base,
                Some(&g),
                "alice",
                &ledger,
                serde_json::json!({"v": 1}),
                Some("t17-same"),
            )
            .unwrap()
        }));
    }
    let mut hashes = Vec::new();
    for h in handles {
        let (status, body) = h.join().unwrap();
        assert_eq!(status, 200, "{body}");
        hashes.push(body["output"]["entry_hash"].as_str().unwrap().to_string());
    }
    assert!(hashes.iter().all(|h| h == &hashes[0]));
    assert_eq!(
        std::fs::read_to_string(dir.join("ledger.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    srv.stop();
}

#[test]
fn t18_concurrent_same_single_use_grant_at_most_one_ok() {
    let dir = root("t18");
    let srv = start(&dir);
    let g = la_grant(true);
    let mut handles = Vec::new();
    for i in 0..16 {
        let base = srv.base.clone();
        let ledger = ledger(&dir);
        let g = g.clone();
        handles.push(std::thread::spawn(move || {
            append(
                &base,
                Some(&g),
                "alice",
                &ledger,
                serde_json::json!({"v": i}),
                Some(&format!("t18-{i}")),
            )
            .unwrap()
            .0
        }));
    }
    let statuses: Vec<u16> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        statuses.iter().filter(|s| **s == 200).count(),
        1,
        "{statuses:?}"
    );
    // Control: multi-use grant, all Ok.
    let multi = la_grant(false);
    for i in 0..4 {
        ok_append(&srv, &dir, &multi, &format!("t18-multi-{i}"));
    }
    srv.stop();
}

#[test]
fn mcp_turns_can_be_read_offline_and_changed_records_are_refused() {
    let dir = root("chat-turns");
    let host = build_production_host(config(&dir)).unwrap();
    let token = host.issue_single_use_scoped_grant("casey", "mc", vec!["model.call".into()], 90);
    let req = serde_json::json!({
        "jsonrpc":"2.0", "method":"tools/call", "id":1,
        "params":{"name":"model-call.chat","arguments":{
            "caller":"casey","grant":token,
            "messages":[{"role":"user","content":"offline demo private text"}]
        }}
    });
    let resp = surface_mcp::dispatch(&host, &surface_mcp::generate_tools(&host), &req).unwrap();
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let id = resp["result"]["receipt"].as_str().unwrap();
    drop(host);
    let log = dir.join("receipts.log");
    let inspect = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_e2e-consumer"))
            .arg("turns")
            .arg("--receipt-log")
            .arg(&log)
            .args(["--receipt-id", id])
            .output()
            .unwrap()
    };
    let result = inspect();
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["verification"], "CHAIN-CONSISTENT");
    assert_eq!(report["receipt_id"], id);
    assert_eq!(report["chat"], resp["result"]["_meta"]["cc.cutecity/chat"]);
    assert_eq!(report["chat"]["turns"][0]["speaker_id"], "caller:casey");
    assert_eq!(report["chat"]["turns"][1]["speaker_id"], "stub:mc");
    assert!(!report.to_string().contains("offline demo private text"));
    // Continue on a different surface after restart. The provider receives
    // the history, the audit log only stores the newly observed suffix.
    let srv = start(&dir);
    let grant = grant("casey", "mc", &["model.call"], 90, true);
    let (status, next) = call_raw(
        &srv.base,
        Some(&grant),
        "casey",
        "mc",
        "chat",
        serde_json::json!({
            "chat_parent_receipt_id": id,
            "messages":[
                {"role":"user","content":"offline demo private text"},
                {"role":"assistant","content":"stub-echo: offline demo private text"},
                {"role":"user","content":"next"}
            ]
        }),
    )
    .unwrap();
    srv.stop();
    assert_eq!(status, 200, "{next}");
    assert_eq!(
        next["chat"]["conversation_id"],
        report["chat"]["conversation_id"]
    );
    assert_eq!(
        next["chat"]["turns"][0]["parent_turn_id"],
        report["chat"]["turns"][1]["turn_id"]
    );
    assert_eq!(next["chat"]["turns"][1]["ordinal"], 4);
    let mut bytes = std::fs::read(&log).unwrap();
    let marker = b"caller:casey";
    let pos = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap();
    bytes[pos + marker.len() - 1] = b'x';
    std::fs::write(&log, bytes).unwrap();
    let changed = inspect();
    assert!(!changed.status.success() && changed.stdout.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
