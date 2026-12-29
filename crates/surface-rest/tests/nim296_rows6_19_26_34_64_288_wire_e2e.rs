//! nim296 rows 6/19/26/34/64/288 wire/production-E2E (night lane R):
//! the production `organelle-rest` binary in the Full36 profile with
//! ORGANELLE_TYPED=1 (typed /v1 for th, untyped /api on the same
//! host), ephemeral loopback port, durable receipt log. Same stable
//! outputs as the MCP twin
//! (`surface-mcp/tests/nim296_rows6_19_26_34_64_288_wire_e2e.rs`) —
//! claim-reconciler (6), lease-queue fencing (19), code-graph-parse
//! adversarial (26), typed-hash (34), publication-fence (64/288).
//! Throwaway all-zero keys; temp pl ledger + claim store under the
//! test write root; proof-ledger repo and dirty e2e-consumer fixture
//! never touched. SIGKILL restart: pre-kill state still resolves.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

const TEST_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn grant(caller: &str, caps: &[&str]) -> String {
    organelle_host::Host::with_grant_key([0u8; 32]).issue_grant(
        caller,
        caps.iter().map(|s| s.to_string()).collect(),
        300,
    )
}

struct Rest {
    child: Child,
    port: u16,
}

fn spawn(root: &PathBuf) -> Rest {
    let mut child = Command::new(env!("CARGO_BIN_EXE_organelle-rest"))
        .env_clear()
        .env("ORGANELLE_GRANT_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_PROFILE", "full36")
        .env("ORGANELLE_TYPED", "1")
        .env("ORGANELLE_WRITE_ROOTS", root)
        .env("ORGANELLE_RECEIPT_LOG", root.join("receipts.log"))
        .env("ORGANELLE_EFFECT_LOG", root.join("effects.log"))
        .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
        .env("ORGANELLE_PL_LEDGER", root.join("pl-ledger.jsonl"))
        .env("WRECK_SEAL_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
        .env("NOTIFY_OUTBOX", root.join("outbox"))
        .env("FILE_CAS_DIR", root.join("cas"))
        .env("ORGANELLE_REST_PORT", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn organelle-rest full36 typed");
    let stderr = child.stderr.take().unwrap();
    let mut reader = BufReader::new(stderr);
    let mut port = None;
    for _ in 0..100 {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if let Some(rest) = line.trim().strip_prefix("organelle-rest: listening on ") {
            port = rest
                .rsplit(':')
                .next()
                .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok());
            break;
        }
    }
    std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = reader.read_to_string(&mut buf);
    });
    Rest {
        child,
        port: port.expect("rest bin printed listening port"),
    }
}

struct Outcome {
    is_err: bool,
    text: String,
    receipt: String,
}

impl Rest {
    fn http(&self, req: &str) -> (u16, Value) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut buf = String::new();
        s.read_to_string(&mut buf).unwrap();
        let status: u16 = buf.split_whitespace().nth(1).unwrap().parse().unwrap();
        let body = buf.split("\r\n\r\n").nth(1).unwrap_or("{}");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }
    fn post(&self, path: &str, caps: &[&str], body: Value) -> Outcome {
        let payload = body.to_string();
        let g = grant("lane-r", caps);
        let (status, resp) = self.http(&format!(
            "POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {g}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ));
        Outcome {
            is_err: status >= 400,
            text: if resp.get("output").is_some() {
                resp["output"].to_string()
            } else {
                resp.to_string()
            },
            receipt: resp["receipt"].as_str().unwrap_or("").to_string(),
        }
    }
    fn call(&self, codon: &str, op: &str, caps: &[&str], input: Value) -> Outcome {
        self.post(
            "/api/organelle/call",
            caps,
            json!({"codon": codon, "op": op, "caller": "lane-r", "input": input}),
        )
    }
    fn typed(&self, op: &str, input: Value) -> Outcome {
        self.post(
            &format!("/v1/organelle/th/{op}"),
            &[],
            json!({"caller": "lane-r", "input": input}),
        )
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ok(out: Outcome, what: &str, expect: &str) -> Outcome {
    assert!(!out.receipt.is_empty(), "{what} receipted: {}", out.text);
    assert!(!out.is_err, "{what} ok, got: {}", out.text);
    assert!(
        out.text.contains(expect),
        "{what} expect {expect:?} in {}",
        out.text
    );
    out
}

fn denied(out: Outcome, what: &str) -> Outcome {
    assert!(
        !out.receipt.is_empty(),
        "{what} denial receipted: {}",
        out.text
    );
    assert!(out.is_err, "{what} denial is an error: {}", out.text);
    out
}

fn field(text: &str, key: &str) -> String {
    let v: Value = serde_json::from_str(text).expect("output JSON");
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {text}"))
        .to_string()
}

#[test]
fn rows6_19_26_34_64_288_rest_wire_mutation_denial_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("rest-rows-r-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut r = spawn(&root);

    // Row 6 claim-reconciler (same stable outputs as MCP twin).
    let store = root.join("claims.jsonl").to_string_lossy().to_string();
    let opened = ok(
        r.call(
            "cr",
            "open-store",
            &["claims.write"],
            json!({"store_path": store}),
        ),
        "cr open-store",
        "grant_token",
    );
    let token = field(&opened.text, "grant_token");
    let claim = |tok: &str| {
        json!({"grant_token": tok, "fix_evidence": ["evidence/ref-1"],
        "proof_script_path": "proofs/p1.py", "commit": "abc123"})
    };
    ok(
        r.call("cr", "ingest-claim", &["claims.write"], claim(&token)),
        "cr ingest",
        "\"claim_id\":\"FC-1\"",
    );
    ok(
        r.call(
            "cr",
            "claim-status",
            &["claims.write"],
            json!({"store_path": store, "claim_id": "FC-1"}),
        ),
        "cr status",
        "INSTANCE_ONLY",
    );
    ok(
        r.call(
            "cr",
            "verify",
            &["claims.write"],
            json!({"store_path": store}),
        ),
        "cr verify",
        "\"ok\":true",
    );
    ok(
        r.call("cr", "ingest-claim", &["claims.write"], claim(&token)),
        "cr ingest2",
        "\"claim_id\":\"FC-2\"",
    );
    denied(
        r.call(
            "cr",
            "ingest-claim",
            &["claims.write"],
            claim(&"ab".repeat(32)),
        ),
        "cr forged",
    );
    denied(
        r.call(
            "cr",
            "open-store",
            &["claims.write"],
            json!({"store_path": "/etc/lane-r-evil.jsonl"}),
        ),
        "cr outside root",
    );
    ok(
        r.call(
            "cr",
            "close-store",
            &["claims.write"],
            json!({"grant_token": token}),
        ),
        "cr close",
        "",
    );
    denied(
        r.call("cr", "ingest-claim", &["claims.write"], claim(&token)),
        "cr revoked",
    );

    // Row 19 lease-queue fencing (stale lease_id refused post-reclaim).
    let lq = ["lease.queue"];
    denied(
        r.call(
            "lq",
            "enqueue",
            &lq,
            json!({"id": "job-0", "payload": {}, "now_ms": 0}),
        ),
        "lq pre-configure",
    );
    ok(
        r.call(
            "lq",
            "configure",
            &lq,
            json!({"config": {"lease_duration_ms": 1000, "max_attempts": 3,
            "backoff": {"kind": "fixed", "delay_ms": 100}, "on_exhausted": "dead_letter"}}),
        ),
        "lq configure",
        "\"ok\":true",
    );
    ok(r.call("lq", "enqueue", &lq,
        json!({"id": "job-1", "payload": {"task": "lane-r"}, "idempotency_key": "k1", "now_ms": 0})),
        "lq enqueue", "enqueued");
    ok(r.call("lq", "enqueue", &lq,
        json!({"id": "job-1b", "payload": {"task": "lane-r"}, "idempotency_key": "k1", "now_ms": 0})),
        "lq duplicate", "duplicate");
    let c1 = ok(
        r.call(
            "lq",
            "claim",
            &lq,
            json!({"claimant": "worker-1", "now_ms": 0}),
        ),
        "lq claim",
        "\"item_id\":\"job-1\"",
    );
    let lease1 = field(&c1.text, "lease_id");
    ok(
        r.call(
            "lq",
            "heartbeat",
            &lq,
            json!({"lease_id": lease1, "claimant": "worker-1", "now_ms": 500}),
        ),
        "lq heartbeat",
        "\"expires_at_ms\":1500",
    );
    let early = ok(
        r.call(
            "lq",
            "claim",
            &lq,
            json!({"claimant": "worker-2", "now_ms": 2200}),
        ),
        "lq backoff claim",
        "null",
    );
    assert_eq!(early.text.trim(), "null", "backoff window: {}", early.text);
    let c2 = ok(
        r.call(
            "lq",
            "claim",
            &lq,
            json!({"claimant": "worker-2", "now_ms": 2400}),
        ),
        "lq reclaim",
        "\"attempt\":2",
    );
    let lease2 = field(&c2.text, "lease_id");
    assert_ne!(lease1, lease2, "reclaim mints a new fencing lease_id");
    denied(
        r.call(
            "lq",
            "heartbeat",
            &lq,
            json!({"lease_id": lease1, "claimant": "worker-1", "now_ms": 2500}),
        ),
        "lq stale heartbeat",
    );
    denied(r.call("lq", "complete", &lq,
        json!({"lease_id": lease1, "claimant": "worker-1", "result": {"ok": true}, "now_ms": 2500})),
        "lq stale complete");
    denied(r.call("lq", "complete", &lq,
        json!({"lease_id": lease2, "claimant": "mallory", "result": {"ok": true}, "now_ms": 2500})),
        "lq wrong claimant");
    ok(r.call("lq", "complete", &lq,
        json!({"lease_id": lease2, "claimant": "worker-2", "result": {"ok": true}, "now_ms": 2600})),
        "lq complete", "done");
    denied(
        r.call(
            "lq",
            "enqueue",
            &[],
            json!({"id": "job-2", "payload": {}, "now_ms": 2600}),
        ),
        "lq no cap",
    );

    // Row 26 code-graph-parse adversarial.
    let src = "fn helper(p: i32) -> i32 { p }\npub fn compute(p: i32) -> i32 { helper(p) }\n";
    let parse = |source: &str, max: u64| {
        json!({
        "config": {"layers": ["call_graph", "data_flow", "ownership"],
                   "max_file_bytes": max, "cross_file_resolution": true},
        "files": [{"path": "src/lib.rs", "crate_name": "demo", "source": source}]})
    };
    let g = ok(
        r.call("cg", "parse", &[], parse(src, 1_000_000)),
        "cg parse",
        "compute",
    );
    assert!(
        g.text.contains("helper") && g.text.contains("calls"),
        "graph edges: {}",
        g.text
    );
    let mutated = ok(
        r.call(
            "cg",
            "parse",
            &[],
            parse(&src.replace("compute", "compute_mutated"), 1_000_000),
        ),
        "cg mutation",
        "compute_mutated",
    );
    assert_ne!(g.text, mutated.text, "source mutation moves graph");
    ok(
        r.call(
            "cg",
            "enclosing_functions",
            &[],
            json!({"source": "fn alpha() {\n    let x = 1;\n}\n\nfn beta() {\n    let y = 2;\n}\n",
               "ranges": [[5, 7]]}),
        ),
        "cg enclosing",
        "beta",
    );
    denied(
        r.call(
            "cg",
            "parse",
            &[],
            json!({"config": {"layers": [], "max_file_bytes": 1000, "cross_file_resolution": true},
               "files": [{"path": "src/lib.rs", "crate_name": "demo", "source": src}]}),
        ),
        "cg empty layers",
    );
    denied(r.call("cg", "parse", &[], parse(src, 8)), "cg oversize");
    denied(
        r.call(
            "cg",
            "parse",
            &[],
            json!({"config": {"layers": ["call_graph"], "max_file_bytes": 1000,
                          "cross_file_resolution": true}}),
        ),
        "cg missing files",
    );

    // Rows 64/288 publication-fence.
    ok(
        r.call("pf", "seen", &[], json!({"digest": "lane-r-digest"})),
        "pf seen",
        "\"seen\":false",
    );
    ok(
        r.call(
            "pf",
            "seen_many",
            &[],
            json!({"digests": ["lane-r-digest", "other"]}),
        ),
        "pf seen_many",
        "bound_count",
    );
    denied(
        r.call("pf", "seen_many", &[], json!({"digests": "not-an-array"})),
        "pf malformed",
    );
    denied(r.call("pf", "seen", &[], json!({})), "pf missing digest");

    // Row 34 typed-hash over typed /v1.
    ok(
        r.typed("sha256", json!({"text": "abc"})),
        "th sha256",
        ABC_SHA256,
    );
    ok(
        r.typed("verify", json!({"text": "abc", "expected_hex": ABC_SHA256})),
        "th verify",
        "\"matches\":true",
    );
    ok(
        r.typed("verify", json!({"text": "abd", "expected_hex": ABC_SHA256})),
        "th verify mutation",
        "\"matches\":false",
    );
    let mutated = ok(
        r.typed("sha256", json!({"text": "abd"})),
        "th mutation",
        "\"hex\"",
    );
    assert!(
        !mutated.text.contains(ABC_SHA256),
        "text mutation moves digest"
    );
    denied(
        r.typed("verify", json!({"text": "abc"})),
        "th missing expected_hex",
    );
    denied(r.typed("sha256", json!({"text": 123})), "th malformed text");

    // SIGKILL restart: claim store + fence still resolve on same state.
    r.kill();
    let mut r2 = spawn(&root);
    ok(
        r2.call(
            "cr",
            "verify",
            &["claims.write"],
            json!({"store_path": store}),
        ),
        "cr verify post-restart",
        "\"ok\":true",
    );
    ok(
        r2.call("pf", "seen", &[], json!({"digest": "lane-r-digest"})),
        "pf seen post-restart",
        "\"seen\":false",
    );
    ok(
        r2.typed("sha256", json!({"text": "abc"})),
        "th post-restart",
        ABC_SHA256,
    );
    r2.kill();
    let _ = std::fs::remove_dir_all(&root);
}
