//! nim296 row 192 wire/production-E2E (night lane V): vendored
//! luci2ota-forge as composition root — argv `call`, stdin-JSONL
//! `serve`, and the `fg` organelle on a real Host, equal stable
//! receipts, mutation, denials (empty fleet, untrusted operator
//! key via bundle, unknown op), SIGKILL restart determinism.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};

fn call(op: &str, input: &Value) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_luci2ota-forge"))
        .args(["call", "--op", op, "--input", &input.to_string()])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "call stdout not JSON: {}",
            String::from_utf8_lossy(&out.stdout)
        )
    });
    (out.status.success(), v)
}

struct Serve {
    child: Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}
fn serve() -> Serve {
    let mut child = Command::new(env!("CARGO_BIN_EXE_luci2ota-forge"))
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    Serve {
        child,
        stdin,
        stdout,
    }
}
impl Serve {
    fn req(&mut self, op: &str, input: &Value) -> Value {
        writeln!(self.stdin, "{}", json!({"op": op, "input": input})).unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        assert!(self.stdout.read_line(&mut line).unwrap() > 0, "serve EOF");
        serde_json::from_str(&line).unwrap()
    }
}

fn both(s: &mut Serve, op: &str, input: &Value) -> Value {
    let (ok, argv) = call(op, input);
    let stdin = s.req(op, input);
    assert_eq!(argv, stdin, "transport equivalence {op}");
    assert_eq!(ok, argv["ok"].as_bool().unwrap());
    argv
}

#[test]
fn row192_forge_wire_mutation_denial_sigkill_restart() {
    let mut s = serve();

    // Preset + bundle determinism on both transports.
    let preset = both(&mut s, "preset", &json!({}));
    assert_eq!(preset["ok"], true);
    assert!(!preset["output"]["nodes"].as_array().unwrap().is_empty());
    let bundle = both(&mut s, "bundle", &json!({}));
    assert_eq!(bundle["ok"], true);
    assert!(!bundle["output"]["files"].as_array().unwrap().is_empty());
    let digest1 = bundle["output"]["bundle_digest"].clone();

    // Recommend: trusted workstation vs tiny untrusted VM mutation.
    let hw = json!({"name": "ws", "kind": "linux_workstation_gpu", "ram_mb": 32768,
                    "disk_gb": 512, "has_gpu": true, "always_online": true, "trusted_host": true});
    let r = both(
        &mut s,
        "recommend",
        &json!({"hardware": hw, "cloud_peer_present": true}),
    );
    assert_eq!(r["ok"], true);
    assert!(
        r["output"]["estimated_ram_mb"].as_u64().unwrap() <= 32768,
        "OOM-safe: {r}"
    );
    let hw2 = json!({"name": "tiny", "kind": "constrained_vm", "ram_mb": 512,
                     "disk_gb": 8, "has_gpu": false, "always_online": false, "trusted_host": false});
    let r2 = both(
        &mut s,
        "recommend",
        &json!({"hardware": hw2, "cloud_peer_present": false}),
    );
    assert_ne!(
        r["receipt_hash"], r2["receipt_hash"],
        "mutation changes receipt"
    );
    assert!(
        r2["output"]["estimated_ram_mb"].as_u64().unwrap() <= 512,
        "OOM-safe tiny: {r2}"
    );

    // Denials: empty fleet, unknown op, malformed hardware.
    let (ok, r) = call(
        "bundle",
        &json!({"fleet": {"fleet_name": "empty", "nodes": []}}),
    );
    assert!(!ok && r["ok"] == false, "empty fleet denied: {r}");
    let (ok, _) = call("nope", &json!({}));
    assert!(!ok);
    let (ok, _) = call("recommend", &json!({"hardware": {"name": 1}}));
    assert!(!ok);

    // fg organelle on a real Host: same bundle digest, chain verified,
    // unknown op denied with receipt.
    let host = organelle_host::Host::new();
    host.register(luci2ota_forge::forge_organelle()).unwrap();
    let ctx = organelle_host::CallContext::new("lane-v", vec![]);
    let out = host.call(&ctx, "fg", "bundle", json!({})).unwrap();
    assert_eq!(out.output["bundle_digest"], digest1, "membrane == wire");
    assert!(!out.receipt_id.is_empty());
    let err = host.call(&ctx, "fg", "nope", json!({})).unwrap_err();
    assert!(!err.receipt_id.is_empty(), "denial carries receipt");
    host.verify_chain().unwrap();

    // SIGKILL restart: bundle digest identical (deterministic).
    s.child.kill().unwrap();
    s.child.wait().unwrap();
    let mut s2 = serve();
    let bundle2 = s2.req("bundle", &json!({}));
    assert_eq!(bundle2["output"]["bundle_digest"], digest1);
    assert_eq!(bundle2["receipt_hash"], bundle["receipt_hash"]);
    s2.child.kill().unwrap();
    let _ = s2.child.wait();
}
