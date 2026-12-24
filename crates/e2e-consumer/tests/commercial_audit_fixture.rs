//! Commercial-audit fixture E2E (controlled local fixture only; no
//! production-readiness claim). One lifecycle demonstrating together:
//! scoped MCP discovery, crash-safe execution + restart reconciliation,
//! independent signed-anchor verification, exact model-pin refusal of
//! substitution, durable denial + single-use replay evidence.

use e2e_consumer::{
    anchor_from_log, append, mint, sign_anchor, verify_claim_proven, Claim, VerifyLevel,
};
use organelle_composition::{build_production_host, EvidenceStore, ProductionConfig, Profile};
use organelle_host::CallVerdict;
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use ref_model_call_live::{
    ChatMessage, ChatRequest, FailoverPolicy, Lane, MemorySink, ModelCallError, ModelCaller,
    ModelStrategy, NoCredentials, NoGuard, RouterConfig,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const KEY: [u8; 32] = [7u8; 32];
const ANCHOR_KEY: [u8; 32] = [9u8; 32];
static CTR: AtomicU64 = AtomicU64::new(0);

fn root() -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "commercial-audit-fixture-{}-{}",
        std::process::id(),
        CTR.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("intake")).unwrap();
    // Controlled intake fixture: isolated, inventoried by hash in the
    // audit entry itself.
    std::fs::write(p.join("intake/subject.txt"), b"fixture subject v1\n").unwrap();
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
    let handle = surface_rest::spawn(host.clone(), 0).unwrap();
    Server { base: handle.base_url(), handle, host }
}
impl Server {
    fn stop(self) {
        self.handle.shutdown();
        drop(self.host);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

fn grant(caller: &str, codon: &str, caps: &[&str], single: bool) -> String {
    mint(KEY, caller, codon, caps.iter().map(|s| s.to_string()).collect(), 300, single)
}

#[derive(Clone, Default)]
struct FakeTransport {
    sent: Arc<Mutex<Vec<String>>>,
}
impl HttpsTransport for FakeTransport {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.sent.lock().unwrap().push(req.url.clone());
        // Pinned lane is down; any other lane would answer — substitution
        // must still be refused.
        if req.url.contains("pinned.test") {
            Err(TransportError::Network("fixture lane down".into()))
        } else {
            let body = serde_json::json!({"model":"other-model","choices":[{"message":{"role":"assistant","content":"substitute"}}]});
            Ok(HttpsResponse { status: 200, headers: vec![], body: serde_json::to_vec(&body).unwrap(), truncated: false })
        }
    }
}
fn lane(name: &str, model: &str) -> Lane {
    Lane {
        name: name.into(),
        base_url: format!("https://{name}.test/v1"),
        credential: None,
        models: vec![model.into()],
        strategy: ModelStrategy::PoolOrder,
        timeout_ms: 5_000,
        model_timeouts_ms: vec![],
        max_response_bytes: 1_048_576,
        allow_http: false,
        abort_lane_on_429: false,
        headers: vec![],
    }
}

#[test]
fn commercial_audit_fixture_lifecycle() {
    let dir = root();
    let srv = start(&dir);

    // 1. Scoped MCP discovery: ledger grant sees ledger tool, not kv;
    //    no grant refused, never full registry.
    let tools = surface_mcp::generate_tools(&srv.host);
    let list = |params: serde_json::Value| {
        surface_mcp::dispatch(&srv.host, &tools, &serde_json::json!(
            {"jsonrpc":"2.0","id":1,"method":"tools/list","params":params})).unwrap()
    };
    let auditor = grant("auditor", "la", &["ledger.write"], false);
    let resp = list(serde_json::json!({"grant": auditor}));
    let names: Vec<&str> = resp["result"]["tools"].as_array().unwrap()
        .iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.iter().any(|n| n.contains("ledger")), "{names:?}");
    assert!(!names.contains(&"kv-store.put"), "{names:?}");
    assert!(list(serde_json::json!({})).get("error").is_some());

    // 2. Exact model pin: pinned lane down => PinFailed, exactly one
    //    attempt, no substitution to the healthy lane.
    let transport = FakeTransport::default();
    let probe = transport.clone();
    let caller = ModelCaller::new(
        RouterConfig {
            lanes: vec![lane("pinned", "exact-model-1"), lane("other", "other-model")],
            aliases: vec![],
            failover: FailoverPolicy { failover_statuses: vec![503], failover_on_5xx: true, failover_on_transport_error: true, max_attempts: None },
        },
        transport, NoCredentials, NoGuard, MemorySink::new(),
    ).unwrap();
    let err = caller.chat(&ChatRequest::new(vec![ChatMessage::text("user", "audit")])
        .model("pinned/exact-model-1").purpose("commercial-audit-fixture")).unwrap_err();
    assert!(matches!(err, ModelCallError::PinFailed { .. }), "{err}");
    assert_eq!(probe.sent.lock().unwrap().len(), 1);

    // 3. Audit finding appended under single-use grant; denial without
    //    grant is receipted and writes nothing extra.
    let ledger = dir.join("audit-ledger.jsonl");
    let ledger_s = ledger.to_string_lossy().into_owned();
    let finding = serde_json::json!({
        "kind": "commercial-audit-fixture",
        "subject": "intake/subject.txt",
        "finding": "fixture-only deterministic check",
        "model_pin": "pinned/exact-model-1",
        "pin_outcome": "PinFailed-no-substitution",
    });
    let single = grant("auditor", "la", &["ledger.write"], true);
    let (status, body) = append(&srv.base, Some(&single), "auditor", &ledger_s,
        finding.clone(), Some("audit-fixture-1")).unwrap();
    assert_eq!(status, 200, "{body}");
    let receipt = body["receipt"].as_str().unwrap().to_string();
    let entry_hash = body["output"]["entry_hash"].as_str().unwrap().to_string();

    let (status, denied) = append(&srv.base, None, "auditor", &ledger_s,
        finding.clone(), Some("audit-fixture-denied")).unwrap();
    assert_ne!(status, 200);
    assert!(!denied["receipt"].as_str().unwrap().is_empty());

    // 4. Crash/restart reconciliation: drop + rebuild over same durable
    //    logs; spent single-use grant replay denied; idempotent retry
    //    with fresh grant duplicates nothing.
    srv.stop();
    let srv = start(&dir);
    let (status, replay) = append(&srv.base, Some(&single), "auditor", &ledger_s,
        finding.clone(), Some("audit-fixture-replay")).unwrap();
    assert_ne!(status, 200, "{replay}");
    assert!(!replay["receipt"].as_str().unwrap().is_empty());
    let fresh = grant("auditor", "la", &["ledger.write"], true);
    let (status, retry) = append(&srv.base, Some(&fresh), "auditor", &ledger_s,
        finding, Some("audit-fixture-1")).unwrap();
    assert_eq!(status, 200, "{retry}");
    assert_eq!(retry["output"]["duplicate"], serde_json::json!(true), "{retry}");
    assert_eq!(std::fs::read_to_string(&ledger).unwrap().lines().count(), 1);
    srv.stop();

    // 5. Independent verification: signed anchor proves the anchored
    //    prefix; wrong anchor key refused (negative control).
    let signed = sign_anchor(anchor_from_log(&dir.join("receipts.log")).unwrap(),
        ANCHOR_KEY, Some("fixture-anchor".into()));
    let claim = Claim {
        receipt_id: &receipt,
        caller: Some("auditor"),
        codon: Some("la"),
        op: Some("append"),
        verdict: Some(CallVerdict::Ok),
        capability: Some("ledger.write"),
        ledger: Some((&ledger, &entry_hash, Some("audit-fixture-1"))),
        anchor: None,
    };
    let (_r, level) = verify_claim_proven(&dir.join("receipts.log"), &claim, &signed, ANCHOR_KEY).unwrap();
    assert_eq!(level, VerifyLevel::Proven);
    assert!(verify_claim_proven(&dir.join("receipts.log"), &claim, &signed, [3u8; 32]).is_err());
}
