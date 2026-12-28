//! nim296 row 12 wire/production-E2E (night lane L): the production
//! `organelle-rest` binary (mcp13 profile selected explicitly,
//! ephemeral loopback port, durable receipt log) driven over real
//! HTTP: OpenAPI from manifests, grant-Bearer call with receipt,
//! no-grant and claimed-capabilities denials with receipts, SIGKILL
//! restart over the same durable state. Throwaway grant key.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

const TEST_GRANT_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";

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
        .env("ORGANELLE_GRANT_KEY", TEST_GRANT_KEY_HEX)
        .env("ORGANELLE_PROFILE", "mcp13")
        .env("ORGANELLE_WRITE_ROOTS", root)
        .env("ORGANELLE_RECEIPT_LOG", root.join("receipts.log"))
        .env("ORGANELLE_EFFECT_LOG", root.join("effects.log"))
        .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
        .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
        .env("NOTIFY_OUTBOX", root.join("outbox"))
        .env("FILE_CAS_DIR", root.join("cas"))
        .env("ORGANELLE_REST_PORT", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn organelle-rest");
    // The bin prints the actual ephemeral port on stderr.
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
    // Drain stderr so the child never blocks on a full pipe.
    std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = reader.read_to_string(&mut buf);
    });
    Rest {
        child,
        port: port.expect("rest bin printed listening port"),
    }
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
    fn get(&self, path: &str) -> (u16, Value) {
        self.http(&format!(
            "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        ))
    }
    fn post_call(&self, grant: Option<&str>, body: &Value) -> (u16, Value) {
        let payload = body.to_string();
        let auth = grant
            .map(|g| format!("Authorization: Bearer {g}\r\n"))
            .unwrap_or_default();
        self.http(&format!(
            "POST /api/organelle/call HTTP/1.1\r\nHost: x\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        ))
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn row12_rest_wire_denial_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("rest-wire-l-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut srv = spawn(&root);
    // OpenAPI generated from registered manifests.
    let (status, spec) = srv.get("/openapi.json");
    assert_eq!(status, 200);
    assert!(
        spec["paths"]["/api/organelle/tt/transform"].is_object(),
        "{spec}"
    );
    let (status, organelles) = srv.get("/api/organelles");
    assert_eq!(status, 200);
    assert!(organelles["organelles"].as_array().unwrap().len() >= 13);

    // Granted call: output + invocation receipt.
    let body = json!({"codon": "tt", "op": "transform", "caller": "lane-l",
                      "input": {"text": "hi", "mode": "upper"}});
    let (status, resp) = srv.post_call(Some(&grant("lane-l", &[])), &body);
    assert_eq!(status, 200, "{resp}");
    assert_eq!(resp["output"]["result"], json!("HI"));
    let receipt = resp["receipt"].as_str().unwrap().to_string();
    assert!(!receipt.is_empty());

    // Mutation moves output.
    let body2 = json!({"codon": "tt", "op": "transform", "caller": "lane-l",
                       "input": {"text": "hi", "mode": "lower"}});
    let (status, resp2) = srv.post_call(Some(&grant("lane-l", &[])), &body2);
    assert_eq!(status, 200);
    assert_eq!(resp2["output"]["result"], json!("hi"));
    assert_ne!(resp2["receipt"], json!(receipt));

    // Denials: no grant on gated write; claimed capabilities refused.
    let gated = json!({"codon": "kv", "op": "put", "caller": "lane-l",
                       "input": {"key": "a", "value": 1}});
    let (status, denied) = srv.post_call(None, &gated);
    assert!(status >= 400, "{status} {denied}");
    assert!(
        !denied["receipt"].as_str().unwrap_or("").is_empty(),
        "{denied}"
    );
    let claimed = json!({"codon": "kv", "op": "put", "caller": "lane-l",
                         "capabilities": ["kv.write"],
                         "input": {"key": "a", "value": 1}});
    let (status, claimed_resp) = srv.post_call(Some(&grant("lane-l", &[])), &claimed);
    assert!(
        status >= 400,
        "claimed caps refused: {status} {claimed_resp}"
    );

    // Receipts endpoint resolves the granted call's receipt.
    let (status, receipts) = srv.get("/api/receipts?limit=50");
    assert_eq!(status, 200);
    assert!(
        receipts["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == receipt),
        "{receipts}"
    );

    // SIGKILL restart on same durable state: serves again, and the
    // pre-kill receipt is still in the recovered chain.
    srv.kill();
    let mut srv2 = spawn(&root);
    let (status, resp3) = srv2.post_call(Some(&grant("lane-l", &[])), &body);
    assert_eq!(status, 200, "{resp3}");
    let (status, receipts2) = srv2.get("/api/receipts?limit=100");
    assert_eq!(status, 200);
    assert!(
        receipts2["receipts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == receipt),
        "pre-kill receipt recovered"
    );
    srv2.kill();

    let _ = std::fs::remove_dir_all(&root);
}
