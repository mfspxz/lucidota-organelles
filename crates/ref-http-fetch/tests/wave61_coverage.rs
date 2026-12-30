//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::sync::Arc;

fn serve(resp: Vec<u8>) -> (u16, mpsc::Receiver<String>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
        let _ = s.write_all(&resp);
    });
    (port, rx)
}
fn host() -> Arc<Host> {
    let h = Host::new();
    h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
    h.register(ref_http_fetch::organelle()).unwrap();
    h
}
fn call(h: &Arc<Host>, input: Value) -> Result<Value, organelle_host::CallError> {
    h.call(
        &CallContext::new("t", vec!["net.fetch".into()]),
        "hf",
        "fetch",
        input,
    )
    .map(|o| o.output)
}
fn ok_resp(body: &[u8]) -> Vec<u8> {
    let mut r = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

#[test]
fn valid_fetch_preserved() {
    let (port, _rx) = serve(ok_resp(b"hello"));
    let h = host();
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/x")})).unwrap();
    assert_eq!(o["status"], json!(200));
    assert_eq!(o["body"], json!("hello"));
    assert_eq!(o["bytes"], json!(5));
    assert_eq!(o["truncated"], json!(false));
}

#[test]
fn unknown_fields_rejected_and_schema_closed() {
    let (port, _rx) = serve(ok_resp(b"hello"));
    let h = host();
    // typo'd timeout field was silently ignored before wave61
    let e = call(
        &h,
        json!({"url": format!("http://127.0.0.1:{port}/"), "timout_ms": 5}),
    )
    .unwrap_err();
    assert!(e.reason.contains("timout_ms"), "{}", e.reason);
    let m = ref_http_fetch::organelle().manifest();
    let schema = &m.contracts[0].input_schema;
    assert_eq!(schema["additionalProperties"], json!(false), "{schema}");
}

#[test]
fn uppercase_scheme_fetches() {
    // URL schemes are case-insensitive; "HTTP://" was refused before
    // wave61. (Integral-float bounds: host AM-01 schema validation
    // rejects JSON numbers for integer fields before the organelle
    // runs, so that leniency is not observable through the host and
    // is not claimed as a defect fix.)
    let h = host();
    let (port, rx) = serve(ok_resp(b"u"));
    let o = call(&h, json!({"url": format!("HTTP://127.0.0.1:{port}/x")})).unwrap();
    assert_eq!(o["body"], json!("u"));
    let req = rx.recv().unwrap();
    assert!(req.starts_with("GET /x "), "{req}");
}

#[test]
fn malformed_authority_rejected_as_url_before_egress() {
    let h = host();
    for bad in [
        "http:///path",
        "http://127.0.0.1:0/",
        "http://127.0.0.1:99999/",
        "http://127.0.0.1:abc/",
        "http://user@127.0.0.1:9/",
        "http://:8080/",
    ] {
        let e = call(&h, json!({"url": bad})).unwrap_err();
        assert!(e.reason.contains("url"), "{bad}: {}", e.reason);
        assert!(!e.reason.contains("egress denied"), "{bad}: {}", e.reason);
    }
}

#[test]
fn query_or_fragment_only_urls_fetch() {
    let h = host();
    let (port, rx) = serve(ok_resp(b"q"));
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}?x=1")})).unwrap();
    assert_eq!(o["body"], json!("q"));
    let req = rx.recv().unwrap();
    assert!(req.starts_with("GET /?x=1 "), "{req}");
    let (port, rx) = serve(ok_resp(b"f"));
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}#frag")})).unwrap();
    assert_eq!(o["body"], json!("f"));
    let req = rx.recv().unwrap();
    assert!(req.starts_with("GET / "), "{req}");
}

#[test]
fn binary_body_loss_is_flagged() {
    let h = host();
    let (port, _rx) = serve(ok_resp(&[0xff, 0xfe, b'a']));
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/")})).unwrap();
    assert_eq!(o["bytes"], json!(3));
    // lossy UTF-8 conversion was silent before wave61
    assert_eq!(o["body_lossy"], json!(true), "{o}");
    let (port, _rx) = serve(ok_resp("héllo".as_bytes()));
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/")})).unwrap();
    assert_eq!(o["body_lossy"], json!(false), "{o}");
    assert_eq!(o["body"], json!("héllo"));
}
