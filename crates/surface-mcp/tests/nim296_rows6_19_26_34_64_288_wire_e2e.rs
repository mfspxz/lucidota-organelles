//! nim296 rows 6/19/26/34/64/288 wire/production-E2E (night lane R):
//! the production `organelle-mcp-stdio` binary in the Full36 profile
//! driven as a real child over MCP stdio — claim-reconciler (6, cr),
//! lease-queue (19, lq, incl. stale-lease fencing adjudication:
//! content-derived lease_id checked at heartbeat/complete, a fenced
//! former holder is refused after reclaim), code-graph-parse (26,
//! cg, adversarial malformed/oversize/empty-layers denials),
//! publication-fence (64/288, pf). Typed-hash (34, th) runs on a
//! second spawn with ORGANELLE_TYPED=1. The REST twin
//! (`surface-rest/tests/nim296_rows6_19_26_34_64_288_wire_e2e.rs`)
//! asserts the same stable outputs over HTTP + typed /v1 — transport
//! equivalence. Throwaway all-zero keys named as such; pl ledger and
//! claim store are temp files under the test write root; the
//! proof-ledger repo and dirty e2e-consumer fixture are never
//! touched. SIGKILL restart: ORL1 receipt prefix preserved.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

const TEST_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn grant(caller: &str, caps: &[&str]) -> String {
    organelle_host::Host::with_grant_key([0u8; 32]).issue_grant(
        caller,
        caps.iter().map(|s| s.to_string()).collect(),
        300,
    )
}

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    next_id: u64,
    stderr: Arc<Mutex<String>>,
}

fn spawn(root: &PathBuf, typed: bool) -> Mcp {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_organelle-mcp-stdio"));
    cmd.env_clear()
        .env("ORGANELLE_GRANT_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_PROFILE", "full36")
        .env("ORGANELLE_WRITE_ROOTS", root)
        .env("ORGANELLE_RECEIPT_LOG", root.join("receipts.log"))
        .env("ORGANELLE_EFFECT_LOG", root.join("effects.log"))
        .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
        .env("ORGANELLE_PL_LEDGER", root.join("pl-ledger.jsonl"))
        .env("WRECK_SEAL_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
        .env("NOTIFY_OUTBOX", root.join("outbox"))
        .env("FILE_CAS_DIR", root.join("cas"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if typed {
        cmd.env("ORGANELLE_TYPED", "1");
    }
    let mut child = cmd.spawn().expect("spawn organelle-mcp-stdio full36");
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut child_stderr = child.stderr.take().unwrap();
    let stderr = Arc::new(Mutex::new(String::new()));
    {
        let sink = Arc::clone(&stderr);
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = child_stderr.read_to_string(&mut buf);
            if let Ok(mut s) = sink.lock() {
                *s = buf;
            }
        });
    }
    Mcp {
        child,
        stdin,
        reader: BufReader::new(stdout),
        next_id: 1,
        stderr,
    }
}

struct Outcome {
    is_err: bool,
    text: String,
    receipt: String,
}

impl Mcp {
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin, "{}", msg).expect("write request");
        self.stdin.flush().expect("flush request");
        let mut line = String::new();
        let n = self.reader.read_line(&mut line).expect("read response");
        assert!(
            n > 0,
            "EOF from child on {method}; stderr: {}",
            self.stderr.lock().unwrap()
        );
        serde_json::from_str(line.trim()).expect("response is JSON")
    }
    fn call(&mut self, tool: &str, caps: &[&str], mut input: Value) -> Outcome {
        input["caller"] = json!("lane-r");
        input["grant"] = json!(grant("lane-r", caps));
        let resp = self.request("tools/call", json!({"name": tool, "arguments": input}));
        let result = &resp["result"];
        assert!(result.is_object(), "tool {tool} resp {resp}");
        Outcome {
            is_err: result["isError"] == json!(true),
            text: result["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            receipt: result["receipt"].as_str().unwrap_or("").to_string(),
        }
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn ok(m: &mut Mcp, tool: &str, caps: &[&str], input: Value, expect: &str) -> Outcome {
    let out = m.call(tool, caps, input);
    assert!(!out.receipt.is_empty(), "{tool} receipted: {}", out.text);
    assert!(!out.is_err, "{tool} ok, got: {}", out.text);
    assert!(
        out.text.contains(expect),
        "{tool} expect {expect:?} in {}",
        out.text
    );
    out
}

fn denied(m: &mut Mcp, tool: &str, caps: &[&str], input: Value) -> Outcome {
    let out = m.call(tool, caps, input);
    assert!(
        !out.receipt.is_empty(),
        "{tool} denial receipted: {}",
        out.text
    );
    assert!(out.is_err, "{tool} denial is an error: {}", out.text);
    out
}

fn field(text: &str, key: &str) -> String {
    let v: Value = serde_json::from_str(text).expect("output JSON");
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {text}"))
        .to_string()
}

fn orl1_receipts(path: &PathBuf) -> Vec<Value> {
    let bytes = std::fs::read(path).expect("receipt log exists");
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        assert_eq!(&bytes[pos..pos + 4], b"ORL1", "frame magic at {pos}");
        let len = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap()) as usize;
        out.push(
            serde_json::from_slice::<Value>(&bytes[pos + 12..pos + 12 + len])
                .expect("receipt JSON"),
        );
        pos += 12 + len;
    }
    for pair in out.windows(2) {
        assert!(pair[1]["seq"].as_u64().unwrap() > pair[0]["seq"].as_u64().unwrap());
        assert_eq!(pair[1]["prev"], pair[0]["id"], "prev links previous id");
    }
    out
}

#[test]
fn rows6_19_26_64_288_full36_mcp_wire_mutation_denial_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("mcp-rows-r-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut m = spawn(&root, false);
    let _ = m.request("initialize", json!({}));
    let caps_all = ["claims.write", "claims.class_close", "lease.queue"];
    let list = m.request("tools/list", json!({"grant": grant("lane-r", &caps_all)}));
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    let codons: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["_meta"]["identity"]["codon"].as_str())
        .collect();
    for codon in ["cr", "lq", "cg", "pf"] {
        assert!(
            codons.contains(&codon),
            "codon {codon} registered in Full36: {codons:?}"
        );
    }

    // Row 6 claim-reconciler: open -> ingest FC-1 -> status -> verify,
    // mutation FC-2, forged-token + outside-root denials, close revokes.
    let store = root.join("claims.jsonl").to_string_lossy().to_string();
    let opened = ok(
        &mut m,
        "claim-reconciler.open-store",
        &["claims.write"],
        json!({"store_path": store}),
        "grant_token",
    );
    let token = field(&opened.text, "grant_token");
    let claim = |tok: &str| {
        json!({"grant_token": tok, "fix_evidence": ["evidence/ref-1"],
        "proof_script_path": "proofs/p1.py", "commit": "abc123"})
    };
    ok(
        &mut m,
        "claim-reconciler.ingest-claim",
        &["claims.write"],
        claim(&token),
        "\"claim_id\":\"FC-1\"",
    );
    ok(
        &mut m,
        "claim-reconciler.claim-status",
        &["claims.write"],
        json!({"store_path": store, "claim_id": "FC-1"}),
        "INSTANCE_ONLY",
    );
    ok(
        &mut m,
        "claim-reconciler.verify",
        &["claims.write"],
        json!({"store_path": store}),
        "\"ok\":true",
    );
    ok(
        &mut m,
        "claim-reconciler.ingest-claim",
        &["claims.write"],
        claim(&token),
        "\"claim_id\":\"FC-2\"",
    );
    denied(
        &mut m,
        "claim-reconciler.ingest-claim",
        &["claims.write"],
        claim(&"ab".repeat(32)),
    );
    denied(
        &mut m,
        "claim-reconciler.open-store",
        &["claims.write"],
        json!({"store_path": "/etc/lane-r-evil.jsonl"}),
    );
    denied(&mut m, "claim-reconciler.ingest-claim", &[], claim(&token));
    ok(
        &mut m,
        "claim-reconciler.close-store",
        &["claims.write"],
        json!({"grant_token": token}),
        "",
    );
    denied(
        &mut m,
        "claim-reconciler.ingest-claim",
        &["claims.write"],
        claim(&token),
    );

    // Row 19 lease-queue + fencing adjudication: lease_id is
    // content-derived at claim; heartbeat/complete check lease_id +
    // claimant + expiry, so a fenced former holder is refused after
    // expiry + reclaim under a new lease_id.
    let lq = ["lease.queue"];
    denied(
        &mut m,
        "lease-queue.enqueue",
        &lq,
        json!({"id": "job-0", "payload": {"task": "early"}, "now_ms": 0}),
    );
    ok(
        &mut m,
        "lease-queue.configure",
        &lq,
        json!({"config": {"lease_duration_ms": 1000, "max_attempts": 3,
            "backoff": {"kind": "fixed", "delay_ms": 100}, "on_exhausted": "dead_letter"}}),
        "\"ok\":true",
    );
    ok(
        &mut m,
        "lease-queue.enqueue",
        &lq,
        json!({"id": "job-1", "payload": {"task": "lane-r"}, "idempotency_key": "k1", "now_ms": 0}),
        "enqueued",
    );
    let dup = ok(
        &mut m,
        "lease-queue.enqueue",
        &lq,
        json!({"id": "job-1b", "payload": {"task": "lane-r"}, "idempotency_key": "k1", "now_ms": 0}),
        "duplicate",
    );
    assert!(
        dup.text.contains("job-1"),
        "duplicate names original: {}",
        dup.text
    );
    let c1 = ok(
        &mut m,
        "lease-queue.claim",
        &lq,
        json!({"claimant": "worker-1", "now_ms": 0}),
        "\"item_id\":\"job-1\"",
    );
    let lease1 = field(&c1.text, "lease_id");
    ok(
        &mut m,
        "lease-queue.heartbeat",
        &lq,
        json!({"lease_id": lease1, "claimant": "worker-1", "now_ms": 500}),
        "\"expires_at_ms\":1500",
    );
    // Expired at 1500; reclaim attempt inside backoff window sees null.
    let early = ok(
        &mut m,
        "lease-queue.claim",
        &lq,
        json!({"claimant": "worker-2", "now_ms": 2200}),
        "null",
    );
    assert_eq!(early.text.trim(), "null", "backoff window: {}", early.text);
    let c2 = ok(
        &mut m,
        "lease-queue.claim",
        &lq,
        json!({"claimant": "worker-2", "now_ms": 2400}),
        "\"attempt\":2",
    );
    let lease2 = field(&c2.text, "lease_id");
    assert_ne!(lease1, lease2, "reclaim mints a new fencing lease_id");
    // Fenced former holder: stale lease_id refused at both insertion points.
    denied(
        &mut m,
        "lease-queue.heartbeat",
        &lq,
        json!({"lease_id": lease1, "claimant": "worker-1", "now_ms": 2500}),
    );
    denied(
        &mut m,
        "lease-queue.complete",
        &lq,
        json!({"lease_id": lease1, "claimant": "worker-1", "result": {"ok": true}, "now_ms": 2500}),
    );
    denied(
        &mut m,
        "lease-queue.complete",
        &lq,
        json!({"lease_id": lease2, "claimant": "mallory", "result": {"ok": true}, "now_ms": 2500}),
    );
    ok(
        &mut m,
        "lease-queue.complete",
        &lq,
        json!({"lease_id": lease2, "claimant": "worker-2", "result": {"ok": true}, "now_ms": 2600}),
        "done",
    );
    denied(
        &mut m,
        "lease-queue.enqueue",
        &[],
        json!({"id": "job-2", "payload": {}, "now_ms": 2600}),
    );

    // Row 26 code-graph-parse: parse + enclosing, mutation moves the
    // graph, adversarial empty-layers / oversize / malformed denials.
    let src = "fn helper(p: i32) -> i32 { p }\npub fn compute(p: i32) -> i32 { helper(p) }\n";
    let parse = |source: &str, max: u64| {
        json!({
        "config": {"layers": ["call_graph", "data_flow", "ownership"],
                   "max_file_bytes": max, "cross_file_resolution": true},
        "files": [{"path": "src/lib.rs", "crate_name": "demo", "source": source}]})
    };
    let g = ok(
        &mut m,
        "code-graph-parse.parse",
        &[],
        parse(src, 1_000_000),
        "compute",
    );
    assert!(
        g.text.contains("helper") && g.text.contains("calls"),
        "graph edges: {}",
        g.text
    );
    let mutated = ok(
        &mut m,
        "code-graph-parse.parse",
        &[],
        parse(&src.replace("compute", "compute_mutated"), 1_000_000),
        "compute_mutated",
    );
    assert_ne!(g.text, mutated.text, "source mutation moves graph");
    ok(
        &mut m,
        "code-graph-parse.enclosing_functions",
        &[],
        json!({"source": "fn alpha() {\n    let x = 1;\n}\n\nfn beta() {\n    let y = 2;\n}\n",
               "ranges": [[5, 7]]}),
        "beta",
    );
    denied(
        &mut m,
        "code-graph-parse.parse",
        &[],
        json!({"config": {"layers": [], "max_file_bytes": 1000, "cross_file_resolution": true},
               "files": [{"path": "src/lib.rs", "crate_name": "demo", "source": src}]}),
    );
    denied(&mut m, "code-graph-parse.parse", &[], parse(src, 8));
    denied(
        &mut m,
        "code-graph-parse.parse",
        &[],
        json!({"config": {"layers": ["call_graph"], "max_file_bytes": 1000,
                          "cross_file_resolution": true}}),
    );

    // Rows 64/288 publication-fence over the temp pl ledger.
    ok(
        &mut m,
        "publication-fence.seen",
        &[],
        json!({"digest": "lane-r-digest"}),
        "\"seen\":false",
    );
    ok(
        &mut m,
        "publication-fence.seen_many",
        &[],
        json!({"digests": ["lane-r-digest", "other"]}),
        "bound_count",
    );
    denied(
        &mut m,
        "publication-fence.seen_many",
        &[],
        json!({"digests": "not-an-array"}),
    );
    denied(&mut m, "publication-fence.seen", &[], json!({}));

    let before = orl1_receipts(&root.join("receipts.log"));
    assert!(
        before
            .iter()
            .any(|r| r["verdict"] == "denied" || r["verdict"] == "Denied"),
        "denials durable in ORL1 chain"
    );
    for codon in ["cr", "lq", "cg", "pf"] {
        assert!(
            before.iter().any(|r| r["codon"] == codon),
            "receipt chain carries {codon}"
        );
    }

    // SIGKILL restart on the same durable state: claim store + chain survive.
    m.kill();
    let mut m2 = spawn(&root, false);
    let _ = m2.request("initialize", json!({}));
    ok(
        &mut m2,
        "claim-reconciler.verify",
        &["claims.write"],
        json!({"store_path": store}),
        "\"ok\":true",
    );
    ok(
        &mut m2,
        "publication-fence.seen",
        &[],
        json!({"digest": "lane-r-digest"}),
        "\"seen\":false",
    );
    m2.kill();
    let after = orl1_receipts(&root.join("receipts.log"));
    assert!(after.len() > before.len(), "chain grew across restart");
    assert_eq!(&after[..before.len()], &before[..], "prefix preserved");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn row34_typed_hash_mcp_typed_wire_mutation_denial() {
    let root = std::env::temp_dir().join(format!("mcp-th-r-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut m = spawn(&root, true);
    let _ = m.request("initialize", json!({}));
    let list = m.request("tools/list", json!({"grant": grant("lane-r", &[])}));
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    assert!(
        tools.iter().any(|t| t["name"] == "typed-hash.sha256"),
        "typed th projected: {tools:?}"
    );
    ok(
        &mut m,
        "typed-hash.sha256",
        &[],
        json!({"text": "abc"}),
        ABC_SHA256,
    );
    ok(
        &mut m,
        "typed-hash.verify",
        &[],
        json!({"text": "abc", "expected_hex": ABC_SHA256}),
        "\"matches\":true",
    );
    // Comparator mutations move the verdict/digest.
    ok(
        &mut m,
        "typed-hash.verify",
        &[],
        json!({"text": "abd", "expected_hex": ABC_SHA256}),
        "\"matches\":false",
    );
    let mutated = ok(
        &mut m,
        "typed-hash.sha256",
        &[],
        json!({"text": "abd"}),
        "\"hex\"",
    );
    assert!(
        !mutated.text.contains(ABC_SHA256),
        "text mutation moves digest"
    );
    denied(&mut m, "typed-hash.verify", &[], json!({"text": "abc"}));
    denied(&mut m, "typed-hash.sha256", &[], json!({"text": 123}));
    m.kill();
    let _ = std::fs::remove_dir_all(&root);
}
