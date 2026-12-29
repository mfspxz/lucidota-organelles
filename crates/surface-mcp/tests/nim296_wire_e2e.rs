//! nim296 wire/production-E2E (night lane L): the production
//! `organelle-mcp-stdio` binary (mcp13 profile, explicit env config,
//! durable ORL1 receipt log) driven as a real child process.
//!
//! Rows covered: 2 host invocation pipeline (receipt per path incl.
//! denials), 3 ORL1 durable receipt log (frames parsed and chain
//! checked after SIGKILL restart), 7 manifest law (input-schema
//! validation denial at the wire), 8 typed dispatcher
//! (ORGANELLE_TYPED=1 staged pipeline), 11 MCP surface (scoped
//! tools/list + tools/call), 35 typed-commit (tc commit/get/verify
//! through the typed surface), 292 requirements/behavior `_meta`,
//! 295 versioned tool identity `_meta` (name@version + digest).
//! Throwaway all-zero grant key, named as such; no NIM, no spend.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

const TEST_GRANT_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";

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
        .env("ORGANELLE_GRANT_KEY", TEST_GRANT_KEY_HEX)
        .env("ORGANELLE_PROFILE", "mcp13")
        .env("ORGANELLE_WRITE_ROOTS", root)
        .env("ORGANELLE_RECEIPT_LOG", root.join("receipts.log"))
        .env("ORGANELLE_EFFECT_LOG", root.join("effects.log"))
        .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
        .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
        .env("NOTIFY_OUTBOX", root.join("outbox"))
        .env("FILE_CAS_DIR", root.join("cas"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if typed {
        cmd.env("ORGANELLE_TYPED", "1");
    }
    let mut child = cmd.spawn().expect("spawn organelle-mcp-stdio");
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
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": arguments}))
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Parse ORL1 frames (magic | u64 LE len | JSON receipt) and verify
/// the chain links: seq strictly increasing, prev = previous id.
fn orl1_receipts(path: &PathBuf) -> Vec<Value> {
    let bytes = std::fs::read(path).expect("receipt log exists");
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        assert_eq!(&bytes[pos..pos + 4], b"ORL1", "frame magic at {pos}");
        let len = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap()) as usize;
        let body = &bytes[pos + 12..pos + 12 + len];
        out.push(serde_json::from_slice::<Value>(body).expect("receipt JSON"));
        pos += 12 + len;
    }
    for pair in out.windows(2) {
        assert!(
            pair[1]["seq"].as_u64().unwrap() > pair[0]["seq"].as_u64().unwrap(),
            "seq monotonic"
        );
        assert_eq!(pair[1]["prev"], pair[0]["id"], "prev links previous id");
    }
    out
}

fn tool<'a>(tools: &'a [Value], name: &str) -> &'a Value {
    tools
        .iter()
        .find(|t| t["name"] == name)
        .unwrap_or_else(|| panic!("tool {name} listed: {tools:?}"))
}

#[test]
fn rows2_3_7_11_292_295_mcp_wire_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("mcp-wire-l-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut m = spawn(&root, false);
    let init = m.request("initialize", json!({}));
    assert_eq!(
        init["result"]["serverInfo"]["name"],
        "parkwreck-organelle-host"
    );

    // Row 11: unauthenticated discovery refused; granted list scoped.
    let unauth = m.request("tools/list", json!({}));
    assert!(unauth.get("error").is_some(), "{unauth}");
    let list = m.request(
        "tools/list",
        json!({"grant": grant("lane-l", &["kv.write"])}),
    );
    let tools = list["result"]["tools"].as_array().unwrap().clone();

    // Rows 292/295: every listed tool carries manifest-derived
    // _meta identity (name@version + 64-hex digest) and
    // requirements/behavior facts.
    for t in &tools {
        let meta = &t["_meta"];
        assert!(
            meta["identity"]["fqn"].as_str().unwrap().contains('@'),
            "{t}"
        );
        assert_eq!(
            meta["identity"]["digest"].as_str().unwrap().len(),
            64,
            "{t}"
        );
        assert!(meta["behavior"]["read_only"].is_boolean(), "{t}");
        assert!(meta["requirements"].is_object(), "{t}");
        // Secrets are never asserted empty by derivation.
        assert!(meta["requirements"].get("secrets").is_none(), "{t}");
    }
    let put = tool(&tools, "kv-store.put");
    assert_eq!(
        put["_meta"]["requirements"]["authorization"]["oauth2_scopes"],
        json!(["kv.write"])
    );
    assert_eq!(put["_meta"]["behavior"]["read_only"], json!(false));
    let get = tool(&tools, "kv-store.get");
    assert_eq!(get["_meta"]["behavior"]["read_only"], json!(true));
    assert_eq!(get["_meta"]["requirements"]["authorization"], Value::Null);
    // Same organelle, same identity digest across its ops.
    assert_eq!(
        put["_meta"]["identity"]["digest"],
        get["_meta"]["identity"]["digest"]
    );

    // Row 2: successful call carries its invocation receipt id.
    let ok = m.call(
        "text-transform.transform",
        json!({"text": "hi", "mode": "upper", "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(ok["result"]["isError"], json!(false), "{ok}");
    let ok_receipt = ok["result"]["receipt"].as_str().unwrap().to_string();
    assert!(!ok_receipt.is_empty());
    let text: Value =
        serde_json::from_str(ok["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["result"], json!("HI"));

    // Mutation: different input, different output (comparator live).
    let mutated = m.call(
        "text-transform.transform",
        json!({"text": "hi", "mode": "lower", "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    let mtext: Value =
        serde_json::from_str(mutated["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mtext["result"], json!("hi"));

    // Row 7: schema-invalid input denied at the wire, receipted.
    let schema_denied = m.call(
        "text-transform.transform",
        json!({"text": 123, "mode": "upper", "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(
        schema_denied["result"]["isError"],
        json!(true),
        "{schema_denied}"
    );
    assert!(!schema_denied["result"]["receipt"]
        .as_str()
        .unwrap()
        .is_empty());

    // Row 2 denial path: gated write without capability, receipted.
    let denied = m.call(
        "kv-store.put",
        json!({"key": "a", "value": 1, "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(denied["result"]["isError"], json!(true), "{denied}");
    assert!(denied["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Denied"));
    assert!(!denied["result"]["receipt"].as_str().unwrap().is_empty());

    // Row 3: durable ORL1 log holds the chain incl. denials, and
    // the returned receipt id is in it.
    let before = orl1_receipts(&root.join("receipts.log"));
    assert!(
        before.iter().any(|r| r["id"] == ok_receipt),
        "ok receipt durable"
    );
    assert!(
        before
            .iter()
            .any(|r| r["verdict"] == "denied" || r["verdict"] == "Denied"),
        "denial receipt durable: {before:?}"
    );

    // SIGKILL, restart on the same state: chain continues, grows.
    m.kill();
    let mut m2 = spawn(&root, false);
    let _ = m2.request("initialize", json!({}));
    let after_call = m2.call(
        "text-transform.transform",
        json!({"text": "back", "mode": "upper", "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(
        after_call["result"]["isError"],
        json!(false),
        "{after_call}"
    );
    m2.kill();
    let after = orl1_receipts(&root.join("receipts.log"));
    assert!(after.len() > before.len(), "chain grew across restart");
    assert_eq!(&after[..before.len()], &before[..], "prefix preserved");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rows8_35_typed_mcp_wire_commit_get_verify() {
    let root = std::env::temp_dir().join(format!("mcp-typed-l-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut m = spawn(&root, true);
    let _ = m.request("initialize", json!({}));
    let list = m.request(
        "tools/list",
        json!({"grant": grant("lane-l", &["tc.commit"])}),
    );
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    let commit_tool = tool(&tools, "typed-commit.commit");
    assert_eq!(
        commit_tool["_meta"]["requirements"]["authorization"]["oauth2_scopes"],
        json!(["tc.commit"])
    );
    assert_eq!(commit_tool["_meta"]["identity"]["codon"], json!("tc"));

    // Row 35 via row 8 staged pipeline: commit, get, verify.
    let committed = m.call(
        "typed-commit.commit",
        json!({"key": "lane-l", "value": {"n": 35}, "parent": "", "caller": "lane-l",
               "grant": grant("lane-l", &["tc.commit"])}),
    );
    assert_eq!(committed["result"]["isError"], json!(false), "{committed}");
    assert_eq!(committed["result"]["truth"]["status"], json!("proven"));
    assert!(!committed["result"]["receipt"].as_str().unwrap().is_empty());
    let out: Value =
        serde_json::from_str(committed["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let commit_id = out["commit_id"].as_str().unwrap().to_string();
    assert_eq!(commit_id.len(), 64);

    // Idempotent by content: same (key, value, parent), same id.
    let again = m.call(
        "typed-commit.commit",
        json!({"key": "lane-l", "value": {"n": 35}, "parent": "", "caller": "lane-l",
               "grant": grant("lane-l", &["tc.commit"])}),
    );
    let out2: Value =
        serde_json::from_str(again["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(out2["commit_id"], json!(commit_id));

    let got = m.call(
        "typed-commit.get",
        json!({"commit_id": commit_id, "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(got["result"]["isError"], json!(false), "{got}");
    let gout: Value =
        serde_json::from_str(got["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(gout["found"], json!(true));

    let verified = m.call(
        "typed-commit.verify",
        json!({"commit_id": commit_id, "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    let vout: Value =
        serde_json::from_str(verified["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vout["hash_matches"], json!(true), "{vout}");

    // Denial: commit without tc.commit capability, receipted.
    let denied = m.call(
        "typed-commit.commit",
        json!({"key": "lane-l", "value": {"n": 36}, "caller": "lane-l",
               "grant": grant("lane-l", &[])}),
    );
    assert_eq!(denied["result"]["isError"], json!(true), "{denied}");

    m.kill();
    // Typed receipts are durable in the same ORL1 log.
    let receipts = orl1_receipts(&root.join("receipts.log"));
    assert!(receipts
        .iter()
        .any(|r| r["codon"] == "tc" && r["op"] == "commit"));

    let _ = std::fs::remove_dir_all(&root);
}
