use organelle_host::Host;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use surface_unix::{spawn_server, UnixClient, WireRequest};

fn sock(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-unix-w162-{tag}-{}.sock",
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
fn raw_req(path: &PathBuf, v: Value) -> Value {
    raw_exchange(path, format!("{v}\n").as_bytes())
}

#[test]
fn valid_roundtrip_preserved_wave162() {
    let h = host();
    let path = sock("valid");
    let srv = spawn_server(h.clone(), &path).unwrap();
    let resp = UnixClient::call(&path, &req(7, &h)).unwrap();
    assert!(resp.ok, "{resp:?}");
    assert!(!resp.receipt.is_empty());
    srv.shutdown();
}

#[test]
fn extended_invisible_wire_identities_rejected() {
    // U+2028/U+E0100 in caller/codon/op reached the host as
    // lookalike identities instead of a wire rejection.
    let h = host();
    let path = sock("invisible");
    let srv = spawn_server(h.clone(), &path).unwrap();
    for (field, bad) in [
        ("caller", "test\u{2028}"),
        ("caller", "test\u{e0100}"),
        ("codon", "kv\u{e0100}"),
        ("op", "put\u{2028}"),
    ] {
        let mut v = serde_json::to_value(req(11, &h)).unwrap();
        v[field] = json!(bad);
        let resp = raw_req(&path, v);
        assert_eq!(resp["ok"], json!(false), "{field} {bad:?}: {resp}");
        assert_eq!(resp["id"], json!(11), "{resp}");
        let reason = resp["error"]["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains(field) && reason.contains("canonical"),
            "{field} invisible not wire-rejected: {resp}"
        );
    }
    srv.shutdown();
}

#[test]
fn missing_null_mistyped_shape_named() {
    let h = host();
    let path = sock("shape");
    let srv = spawn_server(h.clone(), &path).unwrap();
    let base = serde_json::to_value(req(12, &h)).unwrap();
    for (field, value, shape) in [
        ("caller", json!(null), "null"),
        ("codon", json!(42), "number"),
        ("op", json!([]), "array"),
        ("grant", json!(true), "boolean"),
        ("id", json!("12"), "string"),
    ] {
        let mut v = base.clone();
        v[field] = value;
        let resp = raw_req(&path, v);
        let reason = resp["error"]["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains(field) && reason.contains(shape),
            "{field} shape {shape} not named: {resp}"
        );
    }
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("caller");
    let resp = raw_req(&path, v);
    let reason = resp["error"]["reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("caller") && reason.contains("missing"),
        "missing caller not named: {resp}"
    );
    srv.shutdown();
}

#[test]
fn non_object_and_unknown_field_shape_named() {
    let h = host();
    let path = sock("nonobj");
    let srv = spawn_server(h.clone(), &path).unwrap();
    for (line, shape) in [("[]\n", "array"), ("\"x\"\n", "string"), ("42\n", "number")] {
        let resp = raw_exchange(&path, line.as_bytes());
        let reason = resp["error"]["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains(shape),
            "non-object {line:?} shape not named: {resp}"
        );
    }
    let mut v = serde_json::to_value(req(13, &h)).unwrap();
    v["capabilities\u{e0100}"] = json!(42);
    let resp = raw_req(&path, v);
    let reason = resp["error"]["reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("unknown field") && reason.contains("number"),
        "unknown field shape not named: {resp}"
    );
    assert!(!reason.contains('\u{e0100}'), "echo unmasked: {resp}");
    srv.shutdown();
}

#[test]
fn noncanonical_grant_wire_rejected_empty_still_host_denied() {
    let h = host();
    let path = sock("grant");
    let srv = spawn_server(h.clone(), &path).unwrap();
    for bad in [" abc ", "a b", "abc\u{e0100}", "abc\u{2028}"] {
        let mut v = serde_json::to_value(req(14, &h)).unwrap();
        v["grant"] = json!(bad);
        let resp = raw_req(&path, v);
        let reason = resp["error"]["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains("grant") && reason.contains("canonical"),
            "grant {bad:?} not wire-rejected: {resp}"
        );
        assert_eq!(resp["error"]["verdict"], json!("rejected"), "{resp}");
    }
    // Empty grant still passes through to the host denial (pinned).
    let mut v = serde_json::to_value(req(15, &h)).unwrap();
    v["grant"] = json!("");
    let resp = raw_req(&path, v);
    assert_eq!(resp["ok"], json!(false), "{resp}");
    assert!(!resp["receipt"].as_str().unwrap_or("").is_empty(), "{resp}");
    srv.shutdown();
}

#[test]
fn client_rejects_noncanonical_response_fields() {
    // A fake server could return invisible-carrying verdict/receipt
    // identities; the client accepted them as protocol results.
    for (tag, resp_line) in [
        (
            "verdict",
            "{\"id\":21,\"ok\":false,\"output\":null,\"error\":{\"verdict\":\"denied\u{e0100}\",\"reason\":\"no\"},\"receipt\":\"r1\"}\n",
        ),
        (
            "receipt",
            "{\"id\":21,\"ok\":true,\"output\":{},\"error\":null,\"receipt\":\"r 1\u{2028}\"}\n",
        ),
    ] {
        let path = sock(tag);
        let listener = UnixListener::bind(&path).unwrap();
        let line = resp_line.to_string();
        let th = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            let _ = reader.read_line(&mut req_line);
            let _ = stream.write_all(line.as_bytes());
        });
        let h = host();
        let r = UnixClient::call(&path, &req(21, &h));
        assert!(r.is_err(), "{tag} noncanonical response accepted: {r:?}");
        let _ = th.join();
        let _ = std::fs::remove_file(&path);
    }
}
