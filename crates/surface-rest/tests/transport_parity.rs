//! Patch 0006 — transport parity: MCP / REST / unix over the same
//! production composition must register the same codon set, produce
//! durable receipt + effect reserve/confirm records for a call, and
//! receipt a no-grant denial. Crash-recovery: a host built over an
//! effect log with an unreconciled UNKNOWN reserve refuses to start
//! unless explicitly allowed (bin-level refusal is this same error).
use organelle_composition::{
    build_production_host, profile_codons, EvidenceStore, ProductionConfig, Profile,
};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("org-parity-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(root: &Path, profile: Profile, allow_unreconciled: bool) -> ProductionConfig {
    ProductionConfig {
        grant_key: Some([7u8; 32]),
        profile,
        outbox_dir: root.join("outbox").to_string_lossy().into_owned(),
        cas_dir: root.join("cas").to_string_lossy().into_owned(),
        write_roots: vec![root.to_path_buf()],
        egress_allowlist: vec![],
        receipt_log_path: root.join("receipts.log"),
        replay_log_path: root.join("replay.log"),
        effect_log_path: root.join("effects.log"),
        allow_unreconciled_effects: allow_unreconciled,
        pl_ledger_path: Some(root.join("pl-ledger.jsonl")),
        wreck_seal_key: Some([0xab; 32]),
        vc_trust: None,
        provisioning: organelle_composition::Provisioning::default(),
        evidence_store: EvidenceStore::Empty,
    }
}

fn assert_durable_pair(root: &Path, host: &organelle_host::Host) {
    // Receipt log non-empty on disk; effect log holds a reserve and
    // a confirm for the tt call; no UNKNOWN left unreconciled.
    assert!(std::fs::metadata(root.join("receipts.log")).unwrap().len() > 0);
    let effects = std::fs::read_to_string(root.join("effects.log")).unwrap();
    assert!(effects.contains("\"reserve\""), "{effects}");
    assert!(effects.contains("\"confirm\""), "{effects}");
    assert!(host.unknown_effect_keys().is_empty());
    assert!(host
        .receipts()
        .iter()
        .any(|r| r.codon == "tt" && r.op == "transform"));
}

#[test]
fn codon_sets_equal_across_profiles() {
    for profile in [Profile::Full36, Profile::Mcp13] {
        let root = temp_root(&format!("codons-{profile:?}"));
        let host = build_production_host(config(&root, profile, false)).unwrap();
        let mut want: Vec<String> = profile_codons(profile)
            .iter()
            .map(|s| s.to_string())
            .collect();
        want.sort();
        assert_eq!(host.registered_codons(), want);
    }
}

#[test]
fn rest_call_and_denial_durable() {
    let root = temp_root("rest");
    let host = build_production_host(config(&root, Profile::Full36, false)).unwrap();
    let srv = surface_rest::spawn(host.clone(), 0).unwrap();
    let grant = host.issue_grant("parity", vec![], 300);
    let body = serde_json::json!({"caller":"parity","codon":"tt","op":"transform",
        "input":{"text":"hi","mode":"upper"}})
    .to_string();
    let req = format!(
        "POST /api/organelle/call HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {grant}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut s = std::net::TcpStream::connect(("127.0.0.1", srv.port())).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    assert!(resp.contains("\"HI\""), "{resp}");
    // No-grant denial is receipted, not silent.
    let before = host.receipts().len();
    let req2 = format!(
        "POST /api/organelle/call HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut s = std::net::TcpStream::connect(("127.0.0.1", srv.port())).unwrap();
    s.write_all(req2.as_bytes()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    assert!(host.receipts().len() > before, "denial must receipt");
    srv.shutdown();
    assert_durable_pair(&root, &host);
}

#[test]
fn unix_call_and_denial_durable() {
    let root = temp_root("unix");
    let host = build_production_host(config(&root, Profile::Full36, false)).unwrap();
    let sock = root.join("org.sock");
    let srv = surface_unix::spawn_server(host.clone(), &sock).unwrap();
    let grant = host.issue_grant("parity", vec![], 300);
    let resp = surface_unix::UnixClient::call(
        &sock,
        &surface_unix::WireRequest {
            id: 1,
            caller: "parity".into(),
            grant,
            codon: "tt".into(),
            op: "transform".into(),
            input: serde_json::json!({"text":"hi","mode":"upper"}),
        },
    )
    .unwrap();
    assert!(resp.ok, "{resp:?}");
    assert_eq!(resp.output.unwrap()["result"], serde_json::json!("HI"));
    assert!(!resp.receipt.is_empty());
    let before = host.receipts().len();
    let denied = surface_unix::UnixClient::call(
        &sock,
        &surface_unix::WireRequest {
            id: 2,
            caller: "parity".into(),
            grant: String::new(),
            codon: "tt".into(),
            op: "transform".into(),
            input: serde_json::json!({"text":"hi","mode":"upper"}),
        },
    )
    .unwrap();
    assert!(!denied.ok);
    assert!(host.receipts().len() > before, "denial must receipt");
    srv.shutdown();
    assert_durable_pair(&root, &host);
}

#[test]
fn mcp_dispatch_call_and_denial_durable() {
    let root = temp_root("mcp");
    let host = build_production_host(config(&root, Profile::Full36, false)).unwrap();
    let tools = surface_mcp::generate_tools(&host);
    let grant = host.issue_grant("parity", vec![], 300);
    let out = surface_mcp::dispatch(
        &host,
        &tools,
        &serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"text-transform.transform",
            "arguments":{"text":"hi","mode":"upper","caller":"parity","grant":grant}}}),
    )
    .unwrap();
    assert_eq!(out["result"]["isError"], serde_json::json!(false), "{out}");
    let before = host.receipts().len();
    let denied = surface_mcp::dispatch(
        &host,
        &tools,
        &serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"kv-store.put",
            "arguments":{"key":"a","value":1,"caller":"parity"}}}),
    )
    .unwrap();
    assert_eq!(denied["result"]["isError"], serde_json::json!(true));
    assert!(host.receipts().len() > before, "denial must receipt");
    assert_durable_pair(&root, &host);
}

#[test]
fn unreconciled_unknown_refuses_start_unless_allowed() {
    // Crash-recovery addition: seed an effect log with a reserve and
    // no confirm (crash-in-handle), then composition must refuse.
    let root = temp_root("crash");
    std::fs::write(
        root.join("effects.log"),
        "{\"op\":\"reserve\",\"key\":\"host:tt:transform:deadbeef:1\",\"reserved_ms\":1}\n",
    )
    .unwrap();
    let err = match build_production_host(config(&root, Profile::Full36, false)) {
        Ok(_) => panic!("must refuse unreconciled UNKNOWN"),
        Err(e) => e,
    };
    assert!(err.contains("UNKNOWN"), "{err}");
    let host: Arc<organelle_host::Host> =
        build_production_host(config(&root, Profile::Full36, true)).unwrap();
    assert_eq!(host.unknown_effect_keys().len(), 1);
}
