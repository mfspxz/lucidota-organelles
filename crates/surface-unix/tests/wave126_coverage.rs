use organelle_host::Host;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use surface_unix::{spawn_server, UnixClient, WireRequest, WireResponse};

fn sock(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-unix-w126-{tag}-{}.sock",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&p);
    p
}
fn host() -> Arc<Host> {
    let h = Host::new();
    h.register(ref_kv_store::organelle()).unwrap();
    h
}
fn req(id: u64, h: &Host) -> WireRequest {
    WireRequest {
        id,
        caller: "test".into(),
        grant: h.issue_grant("test", vec!["kv.write".into()], 300),
        codon: "kv".into(),
        op: "put".into(),
        input: json!({"key": "a", "value": 1}),
    }
}
fn raw_exchange(path: &PathBuf, bytes: &[u8]) -> Value {
    let mut stream = UnixStream::connect(path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    stream.write_all(bytes).unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(line.trim()).unwrap_or_else(|e| panic!("bad response {e}: {line:.200}"))
}

#[test]
fn valid_roundtrip_crlf_and_blank_lines_preserved() {
    let h = host();
    let path = sock("valid");
    let srv = spawn_server(h.clone(), &path).unwrap();
    let resp = UnixClient::call(&path, &req(7, &h)).unwrap();
    assert!(resp.ok, "{resp:?}");
    assert_eq!(resp.id, 7);
    assert!(!resp.receipt.is_empty());
    // Blank lines and CRLF framing on one connection stay tolerated.
    let line = serde_json::to_string(&req(8, &h)).unwrap();
    let resp = raw_exchange(&path, format!("\r\n\n{line}\r\n").as_bytes());
    assert_eq!(resp["ok"], json!(true), "{resp}");
    assert_eq!(resp["id"], json!(8));
    srv.shutdown();
    assert!(!path.exists());
}

#[test]
fn oversize_request_line_rejected_and_server_survives() {
    // read_line was unbounded: one connection could force the
    // server to buffer an arbitrary line before any validation.
    let h = host();
    let path = sock("oversize");
    let srv = spawn_server(h.clone(), &path).unwrap();
    let mut big = vec![b'x'; 16 * 1024 * 1024 + 4096];
    big.push(b'\n');
    let resp = raw_exchange(&path, &big);
    assert_eq!(resp["ok"], json!(false), "{resp:.300}");
    let reason = resp["error"]["reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("too large") || reason.contains("cap"),
        "oversize not named: {reason}"
    );
    // Server still serves a normal request afterwards.
    let resp = UnixClient::call(&path, &req(9, &h)).unwrap();
    assert!(resp.ok, "{resp:?}");
    srv.shutdown();
}

#[test]
fn client_rejects_inconsistent_or_mismatched_responses() {
    // The client accepted any parseable response: wrong id,
    // ok+error together, failure without error, empty receipt.
    let cases: Vec<Value> = vec![
        json!({"id": 999, "ok": true, "output": {}, "error": null, "receipt": "r1"}),
        json!({"id": 5, "ok": true, "output": {}, "error": {"verdict": "Denied", "reason": "x"}, "receipt": "r1"}),
        json!({"id": 5, "ok": false, "output": null, "error": null, "receipt": "r1"}),
        json!({"id": 5, "ok": true, "output": {}, "error": null, "receipt": ""}),
        json!({"id": 5, "ok": false, "output": {}, "error": {"verdict": "Denied", "reason": "x"}, "receipt": "r1"}),
    ];
    for (i, canned) in cases.into_iter().enumerate() {
        let path = sock(&format!("fake{i}"));
        let listener = UnixListener::bind(&path).unwrap();
        let body = format!("{canned}\n");
        let t = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let mut w = stream;
            let _ = w.write_all(body.as_bytes());
        });
        let h = host();
        let got = UnixClient::call(&path, &req(5, &h));
        assert!(got.is_err(), "case {i} accepted: {got:?}");
        t.join().unwrap();
        let _ = std::fs::remove_file(&path);
    }
}

#[test]
fn wire_response_unknown_fields_rejected() {
    // WireRequest denied unknown fields; WireResponse/WireError did
    // not, so smuggled fields parsed silently on the client.
    let v: Result<WireResponse, _> = serde_json::from_str(
        r#"{"id":1,"ok":true,"output":{},"error":null,"receipt":"r","capabilities":["admin"]}"#,
    );
    assert!(v.is_err(), "response unknown field accepted");
    let v: Result<WireResponse, _> = serde_json::from_str(
        r#"{"id":1,"ok":false,"output":null,"error":{"verdict":"Denied","reason":"x","extra":1},"receipt":"r"}"#,
    );
    assert!(v.is_err(), "error unknown field accepted");
    // Old wire form without truth/provenance still parses (pinned).
    let v: WireResponse =
        serde_json::from_str(r#"{"id":1,"ok":true,"output":{},"error":null,"receipt":"r"}"#)
            .unwrap();
    assert!(v.truth.is_none() && v.provenance.is_none());
}

#[test]
fn shutdown_does_not_unlink_replaced_foreign_file() {
    // shutdown removed the path unconditionally: if the socket was
    // replaced by someone else's file, shutdown deleted that file.
    let h = host();
    let path = sock("replaced");
    let srv = spawn_server(h.clone(), &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"foreign").unwrap();
    srv.shutdown();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"foreign",
        "shutdown unlinked a foreign file"
    );
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn noncanonical_request_fields_rejected_with_id_preserved() {
    // Padded/invisible/empty caller/codon/op and oversize grants
    // reached the host (denial/not-found with receipt) instead of a
    // wire-level rejection naming the field, id preserved.
    let h = host();
    let path = sock("fields");
    let srv = spawn_server(h.clone(), &path).unwrap();
    let grant = h.issue_grant("test", vec!["kv.write".into()], 300);
    let cases: Vec<Value> = vec![
        json!({"id": 11, "caller": " test", "grant": grant, "codon": "kv", "op": "put", "input": {"key": "a", "value": 1}}),
        json!({"id": 12, "caller": "test", "grant": grant, "codon": "kv\u{fe0f}", "op": "put", "input": {"key": "a", "value": 1}}),
        json!({"id": 13, "caller": "test", "grant": grant, "codon": "kv", "op": "", "input": {"key": "a", "value": 1}}),
        json!({"id": 14, "caller": "", "grant": grant, "codon": "kv", "op": "put", "input": {"key": "a", "value": 1}}),
        json!({"id": 15, "caller": "test", "grant": "g".repeat(100_000), "codon": "kv", "op": "put", "input": {"key": "a", "value": 1}}),
    ];
    for case in cases {
        let id = case["id"].clone();
        let resp = raw_exchange(&path, format!("{case}\n").as_bytes());
        assert_eq!(resp["ok"], json!(false), "{resp:.300}");
        assert_eq!(resp["id"], id, "id not preserved: {resp:.300}");
        assert_eq!(
            resp["error"]["verdict"],
            json!("rejected"),
            "not a wire rejection: {resp:.300}"
        );
    }
    srv.shutdown();
}
