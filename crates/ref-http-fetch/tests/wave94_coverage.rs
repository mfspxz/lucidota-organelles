//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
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
        if let Ok((mut s, _)) = l.accept() {
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
            let _ = s.write_all(&resp);
        }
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
    let h = host();
    let (port, _rx) = serve(ok_resp(b"hello"));
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/x?y=1")})).unwrap();
    assert_eq!(o["status"], 200);
    assert_eq!(o["body"], "hello");
    assert_eq!(o["truncated"], false);
}

#[test]
fn authority_canonical_form_aligned_with_transport() {
    let h = host();
    // These passed normalize_url and egress approval, then died in the
    // transport (or, for trailing dot, should canonicalize and fetch):
    // the three layers disagreed on what a valid authority is.
    for bad in [
        "http://0177.0.0.1/",
        "http://127.0.0.1:080/",
        "http://_bad.example.com/",
        "http://-bad.example.com/",
        "http://bad-.example.com/",
        "http://[:::]/",
        "http://[1:2:3:4:5:6:7:8:9]/",
        "http://999.1.1.1/",
        "http://1.2.3/",
    ] {
        let e = call(&h, json!({"url": bad})).unwrap_err();
        assert!(e.reason.contains("url"), "{bad}: {}", e.reason);
        assert!(!e.reason.contains("egress denied"), "{bad}: {}", e.reason);
    }
    // Trailing-dot FQDN is the same host egress approves; it must fetch,
    // not die in the transport on an empty label.
    let (port, _rx) = serve(ok_resp(b"dot"));
    let o = call(&h, json!({"url": format!("http://127.0.0.1.:{port}/")})).unwrap();
    assert_eq!(o["body"], "dot");
}

#[test]
fn error_echoes_bounded_and_masked() {
    let h = host();
    let big = "x".repeat(100_000) + "\u{202e}";
    // Unknown field echo carried the whole key.
    let e = call(&h, json!({"url":"http://127.0.0.1/", big.clone(): 1})).unwrap_err();
    assert!(e.reason.len() <= 300, "field echo {} chars", e.reason.len());
    assert!(!e.reason.contains('\u{202e}'), "bidi in echo");
    // Unknown op echo, direct trait call (host routes by op name).
    let o = ref_http_fetch::organelle();
    let e = o
        .handle(&CallContext::new("t", vec![]), &*h, &big, json!({}))
        .unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
}

#[test]
fn schema_url_bounded_and_non_object_input_named() {
    let m = ref_http_fetch::organelle().manifest();
    assert_eq!(
        m.contracts[0].input_schema["properties"]["url"]["maxLength"],
        json!(4096)
    );
    // Non-object input was reported as a url error (unknown-field check
    // was skipped for non-objects, url lookup silently null).
    let h = host();
    let o = ref_http_fetch::organelle();
    let e = o
        .handle(&CallContext::new("t", vec![]), &*h, "fetch", json!([1, 2]))
        .unwrap_err();
    assert!(e.message.contains("object"), "{}", e.message);
}

#[test]
fn mistyped_scalars_not_masked_by_bad_url() {
    let h = host();
    // Scalar bounds were checked only after URL normalization, so a
    // mistyped timeout_ms was masked by any url error. (Direct trait
    // call: through the host, schema validation names the scalar first.)
    let o = ref_http_fetch::organelle();
    let e = o
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            "fetch",
            json!({"url":"https://127.0.0.1/", "timeout_ms":"soon"}),
        )
        .unwrap_err();
    assert!(e.message.contains("timeout_ms"), "{}", e.message);
    let e = o
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            "fetch",
            json!({"url":"https://127.0.0.1/", "max_bytes":-5}),
        )
        .unwrap_err();
    assert!(e.message.contains("max_bytes"), "{}", e.message);
}

#[test]
fn no_body_status_not_truncated() {
    // 204/304 carry no body regardless of Content-Length; the client
    // waited for / counted the declared length and flagged truncation.
    let h = host();
    for status in ["204 No Content", "304 Not Modified"] {
        let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 5\r\nConnection: close\r\n\r\n")
            .into_bytes();
        let (port, _rx) = serve(resp);
        let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/")})).unwrap();
        assert_eq!(o["bytes"], 0, "{status}: {o}");
        assert_eq!(o["truncated"], false, "{status}: {o}");
    }
}
