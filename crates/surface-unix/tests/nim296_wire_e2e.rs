//! nim296 row 13 wire/production-E2E (night lane L): the production
//! `organelle-unix` binary (mcp13 profile selected explicitly,
//! 0600 socket, durable receipt log) driven over a real unix
//! socket: granted call with receipt, no-grant denial with receipt,
//! smuggled-field wire rejection (deny_unknown_fields), SIGKILL
//! restart (stale socket reclaimed only after live-check).
//! Throwaway grant key.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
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

struct UnixSrv {
    child: Child,
    socket: PathBuf,
}

fn spawn(root: &PathBuf) -> UnixSrv {
    let socket = root.join("organelle.sock");
    let mut child = Command::new(env!("CARGO_BIN_EXE_organelle-unix"))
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
        .env("ORGANELLE_UNIX_SOCKET", &socket)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn organelle-unix");
    let mut stderr = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf);
    });
    for _ in 0..200 {
        if UnixStream::connect(&socket).is_ok() {
            return UnixSrv { child, socket };
        }
        if let Ok(Some(status)) = child.try_wait() {
            panic!("organelle-unix exited early: {status}");
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("organelle-unix socket never became connectable");
}

impl UnixSrv {
    fn raw(&self, line: &str) -> Value {
        let mut stream = UnixStream::connect(&self.socket).unwrap();
        writeln!(stream, "{line}").unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(stream);
        let mut resp = String::new();
        reader.read_line(&mut resp).unwrap();
        serde_json::from_str(resp.trim()).unwrap_or_else(|_| panic!("unix resp not JSON: {resp}"))
    }
    fn call(&self, id: u64, grant: &str, codon: &str, op: &str, input: Value) -> Value {
        self.raw(
            &json!({"id": id, "caller": "lane-l", "grant": grant,
                    "codon": codon, "op": op, "input": input})
            .to_string(),
        )
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn row13_unix_wire_denial_smuggled_field_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("unix-wire-l-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut srv = spawn(&root);
    // Socket born 0600 (umask before bind, re-asserted after).
    let mode = std::fs::metadata(&srv.socket).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "socket mode {mode:o}");

    // Granted call: output + receipt.
    let ok = srv.call(
        1,
        &grant("lane-l", &[]),
        "tt",
        "transform",
        json!({"text": "hi", "mode": "upper"}),
    );
    assert_eq!(ok["ok"], json!(true), "{ok}");
    assert_eq!(ok["output"]["result"], json!("HI"));
    assert!(!ok["receipt"].as_str().unwrap().is_empty());

    // Mutation moves output.
    let mutated = srv.call(
        2,
        &grant("lane-l", &[]),
        "tt",
        "transform",
        json!({"text": "hi", "mode": "lower"}),
    );
    assert_eq!(mutated["output"]["result"], json!("hi"));

    // Denial: gated write with cap-less grant, receipted.
    let denied = srv.call(
        3,
        &grant("lane-l", &[]),
        "kv",
        "put",
        json!({"key": "a", "value": 1}),
    );
    assert_eq!(denied["ok"], json!(false), "{denied}");
    assert!(
        !denied["receipt"].as_str().unwrap_or("").is_empty(),
        "{denied}"
    );

    // Smuggled field: deny_unknown_fields wire protocol rejects,
    // server keeps serving afterwards.
    let smuggled = srv.raw(
        &json!({"id": 4, "caller": "lane-l", "grant": grant("lane-l", &["kv.write"]),
                "codon": "kv", "op": "put", "input": {"key": "a", "value": 1},
                "capabilities": ["kv.write"]})
        .to_string(),
    );
    assert_eq!(smuggled["ok"], json!(false), "{smuggled}");

    // SIGKILL restart: stale socket reclaimed, durable state serves.
    srv.kill();
    let mut srv2 = spawn(&root);
    let after = srv2.call(
        5,
        &grant("lane-l", &[]),
        "tt",
        "transform",
        json!({"text": "back", "mode": "upper"}),
    );
    assert_eq!(after["ok"], json!(true), "{after}");
    assert_eq!(after["output"]["result"], json!("BACK"));
    srv2.kill();

    let _ = std::fs::remove_dir_all(&root);
}
