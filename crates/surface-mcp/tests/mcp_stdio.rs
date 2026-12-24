//! org-005 — MCP surface over a real child process speaking JSON-RPC 2.0.
//!
//! P0: the child authenticates callers with capability grants. The test
//! seeds the child's grant key via ORGANELLE_GRANT_KEY and mints grants
//! in-process with the same key (the operator's out-of-band issuance path).
//!
//! The bin composes through `build_production_host` and refuses bare
//! launches (M40-E2 patch 0003): every ORGANELLE_* config variable is
//! required, no silent defaults. The harness therefore provisions a
//! per-child temp write root with receipt/effect logs under it and
//! passes the full explicit env (profile mcp13 — the 20-tool surface
//! these tests assert — egress deny-all). Child stderr is captured and
//! surfaced on any request failure instead of an opaque EOF.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Test-only grant key (NOT a secret — 32 zero bytes, hex).
const TEST_GRANT_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn test_host() -> Arc<organelle_host::Host> {
    organelle_host::Host::with_grant_key([0u8; 32])
}

/// Mint a grant the child will accept (same key as the child's).
fn grant(caller: &str, caps: &[&str]) -> String {
    test_host().issue_grant(caller, caps.iter().map(|s| s.to_string()).collect(), 300)
}

struct Mcp {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    reader: BufReader<std::process::ChildStdout>,
    next_id: u64,
    /// Per-child temp dir (write root + logs); removed on drop.
    root: std::path::PathBuf,
    /// Child stderr, drained by a side thread so a full pipe can never
    /// block the child; read back when a request fails.
    stderr: Arc<Mutex<String>>,
}

impl Mcp {
    fn bin_path() -> std::path::PathBuf {
        if let Some(p) = option_env!("CARGO_BIN_EXE_organelle-mcp-stdio") {
            return p.into();
        }
        if let Ok(p) = std::env::var("CARGO_BIN_EXE_organelle-mcp-stdio") {
            return p.into();
        }
        // Fallback: <target>/debug/deps/<test> -> <target>/debug/organelle-mcp-stdio
        let mut p = std::env::current_exe().expect("current exe");
        p.pop();
        p.pop();
        p.push("organelle-mcp-stdio");
        p
    }

    fn spawn() -> Self {
        let bin = Self::bin_path();
        assert!(
            bin.exists(),
            "mcp stdio binary missing at {}",
            bin.display()
        );
        // Unique temp root per child: tests run in parallel threads of
        // one process, and receipt/effect logs must never be shared
        // (a shared effect log would also trip the unreconciled-UNKNOWN
        // startup refusal across children).
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mcp-stdio-test-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp write root");
        let receipt_log = root.join("receipts.log");
        let effect_log = root.join("effects.log");
        let outbox = root.join("outbox");
        let cas = root.join("cas");

        // env_clear: inherited ORGANELLE_* from the test runner's
        // environment must not leak into the child (e.g. an operator's
        // ORGANELLE_ALLOW_UNRECONCILED_EFFECTS=1 would silently change
        // what these tests prove).
        let mut child = Command::new(bin)
            .env_clear()
            .env("ORGANELLE_GRANT_KEY", TEST_GRANT_KEY_HEX)
            .env("ORGANELLE_PROFILE", "mcp13")
            .env("ORGANELLE_WRITE_ROOTS", &root)
            .env("ORGANELLE_RECEIPT_LOG", &receipt_log)
            .env("ORGANELLE_EFFECT_LOG", &effect_log)
            .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
            .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
            .env("NOTIFY_OUTBOX", &outbox)
            .env("FILE_CAS_DIR", &cas)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mcp stdio server");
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
            root,
            stderr,
        }
    }

    /// Panic with the child's stderr + exit status attached, so a
    /// startup refusal reads as its named error, not an EOF parse error.
    fn fail(&mut self, what: &str, detail: &str) -> ! {
        // Give the stderr drain thread a moment to collect the refusal.
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let status = match self.child.try_wait() {
            Ok(Some(s)) => s.to_string(),
            Ok(None) => "still running".to_string(),
            Err(e) => format!("wait error: {e}"),
        };
        let stderr = self
            .stderr
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "<stderr lock poisoned>".to_string());
        panic!(
            "mcp stdio {what} failed: {detail}\nchild status: {status}\nchild stderr:\n{stderr}"
        );
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg =
            serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(e) = writeln!(self.stdin, "{}", serde_json::to_string(&msg).unwrap())
            .and_then(|()| self.stdin.flush())
        {
            self.fail("request write", &format!("{method}: {e}"));
        }
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => self.fail("request read", &format!("{method}: EOF from child")),
            Ok(_) => {}
            Err(e) => self.fail("request read", &format!("{method}: {e}")),
        }
        match serde_json::from_str(line.trim()) {
            Ok(v) => v,
            Err(e) => self.fail("response parse", &format!("{method}: {e} (line: {line:?})")),
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn initialize_and_list() {
    let mut m = Mcp::spawn();
    let init = m.request("initialize", serde_json::json!({}));
    assert_eq!(
        init["result"]["serverInfo"]["name"],
        serde_json::json!("parkwreck-organelle-host")
    );
    // Row 11 scoped discovery: unauthenticated list is refused, never
    // the full registry.
    let unauth = m.request("tools/list", serde_json::json!({}));
    assert!(unauth.get("error").is_some(), "{unauth}");
    assert!(unauth.get("result").is_none());
    // A grant with no capabilities sees only capability-free tools:
    // strictly fewer than the 22-tool full surface, and no kv.write tool.
    let g = grant("mcp-test", &[]);
    let list = m.request("tools/list", serde_json::json!({"grant": g}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(!tools.is_empty(), "{tools:?}");
    assert!(tools.len() < 22, "scoped list must shrink: {tools:?}");
    assert!(
        tools.iter().all(|t| t["name"] != "kv-store.put"),
        "kv.write tool leaked to cap-less grant: {tools:?}"
    );
}

#[test]
fn call_tool_ok() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    let g = grant("mcp-test", &[]);
    let out = m.request(
        "tools/call",
        serde_json::json!({
            "name": "text-transform.transform",
            "arguments": {"text": "hi", "mode": "upper", "caller": "mcp-test", "grant": g},
        }),
    );
    assert_eq!(out["result"]["isError"], serde_json::json!(false));
    let text = out["result"]["content"][0]["text"].as_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(v["result"], serde_json::json!("HI"));
}

#[test]
fn call_denied_is_error_not_crash() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    // No grant at all -> fail-closed denial, not a crash, not a pass.
    let out = m.request(
        "tools/call",
        serde_json::json!({
            "name": "kv-store.put",
            "arguments": {"key": "a", "value": 1, "caller": "mcp-test"},
        }),
    );
    assert_eq!(out["result"]["isError"], serde_json::json!(true));
    assert!(out["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Denied"));
}

#[test]
fn forged_grant_over_stdio_denied() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    // Valid grant, then tamper the payload: signature must fail at the
    // real process boundary too.
    let good = grant("mcp-test", &["kv.write"]);
    let (payload_hex, tag) = good.split_once('.').unwrap();
    let mut chars: Vec<char> = payload_hex.chars().collect();
    chars[0] = if chars[0] == '0' { '1' } else { '0' };
    let forged = format!("{}.{}", chars.into_iter().collect::<String>(), tag);
    let out = m.request(
        "tools/call",
        serde_json::json!({
            "name": "kv-store.put",
            "arguments": {"key": "a", "value": 1, "caller": "mcp-test", "grant": forged},
        }),
    );
    assert_eq!(out["result"]["isError"], serde_json::json!(true));
    let text = out["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Denied"), "{text}");
    assert!(text.contains("signature"), "{text}");
}

#[test]
fn unknown_tool_and_method() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    let out = m.request(
        "tools/call",
        serde_json::json!({"name": "nope.nope", "arguments": {}}),
    );
    assert_eq!(out["error"]["code"], serde_json::json!(-32602));
    let out2 = m.request("frobnicate", serde_json::json!({}));
    assert_eq!(out2["error"]["code"], serde_json::json!(-32601));
}

#[test]
fn kv_state_within_session() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    let g = grant("t", &["kv.write"]);
    let put = m.request(
        "tools/call",
        serde_json::json!({
            "name": "kv-store.put",
            "arguments": {"key": "k", "value": "v", "caller": "t", "grant": g},
        }),
    );
    assert_eq!(put["result"]["isError"], serde_json::json!(false));
    let g2 = grant("t", &[]);
    let get = m.request(
        "tools/call",
        serde_json::json!({
            "name": "kv-store.get",
            "arguments": {"key": "k", "caller": "t", "grant": g2},
        }),
    );
    let text = get["result"]["content"][0]["text"].as_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(v["value"], serde_json::json!("v"));
}

fn oj_claim_args(caller: &str, grant: Option<String>) -> serde_json::Value {
    let mut args = serde_json::json!({
        "artifact": "artifact:sha256:aaa",
        "probe": "probe:late-transit-v1",
        "witness": "witness:kim",
        "scope": "city:q5",
        "subject": "building:1",
        "now": 100,
        "satisfied_permille": 950,
        "denominator": {
            "population": 15000,
            "selection": "independent-access-records",
            "start": 10,
            "end": 90,
            "dedup": true,
            "excluded_strata": "non-attempters-probed",
            "leavers_recorded": true,
            "e_permille": 50,
            "expiry": 200
        },
        "caller": caller,
    });
    if let Some(g) = grant {
        args["grant"] = serde_json::json!(g);
    }
    args
}

#[test]
fn oj_judge_ungranted_denied_over_stdio() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    // Grant without the ontology.judge capability -> host denial
    // before the judge runs, not a verdict.
    let g = grant("mcp-test", &[]);
    let out = m.request(
        "tools/call",
        serde_json::json!({
            "name": "ontology-judge.judge",
            "arguments": oj_claim_args("mcp-test", Some(g)),
        }),
    );
    assert_eq!(out["result"]["isError"], serde_json::json!(true));
    let text = out["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("missing capability \"ontology.judge\" for oj.judge"),
        "{text}"
    );
}

#[test]
fn oj_judge_granted_withheld_empty_store_over_stdio() {
    let mut m = Mcp::spawn();
    let _ = m.request("initialize", serde_json::json!({}));
    // Granted, but the stdio binary registers the fail-closed
    // empty-store judge: withheld unresolved-pointer, never an
    // endorsement, until store provisioning exists.
    let g = grant("mcp-test", &["ontology.judge"]);
    let out = m.request(
        "tools/call",
        serde_json::json!({
            "name": "ontology-judge.judge",
            "arguments": oj_claim_args("mcp-test", Some(g)),
        }),
    );
    assert_eq!(out["result"]["isError"], serde_json::json!(false));
    let text = out["result"]["content"][0]["text"].as_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(v["verdict"], serde_json::json!("withheld"));
    assert_eq!(v["reason"], serde_json::json!("unresolved-pointer"));
}
