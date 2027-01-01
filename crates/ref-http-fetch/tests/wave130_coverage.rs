//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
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
            let mut buf = [0u8; 8192];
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
fn valid_fetch_preserved_wave130() {
    let h = host();
    let (port, rx) = serve(ok_resp(b"hello"));
    let o = call(
        &h,
        json!({"url": format!("http://127.0.0.1:{port}/x?y=1"), "timeout_ms": 5000}),
    )
    .unwrap();
    assert_eq!(o["status"], 200);
    assert_eq!(o["body"], "hello");
    assert!(rx.recv().unwrap().starts_with("GET /x?y=1 HTTP/1.1"));
}

#[test]
fn extended_invisibles_masked_in_field_echo() {
    let h = host();
    let key = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = call(&h, json!({"url":"http://127.0.0.1/", key:1})).unwrap_err();
    assert!(
        !e.reason.contains('\u{e0100}') && !e.reason.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.reason
    );
    assert!(e.reason.contains('\u{2026}'), "no marker: {}", e.reason);
}

#[test]
fn missing_null_mistyped_distinct() {
    // Direct handler surface: the host schema layer distinguishes
    // these, but the handler itself conflated missing/null/mistyped
    // into one message (other callers reach the handler directly).
    let h = host();
    let org = ref_http_fetch::organelle();
    let ctx = CallContext::new("t", vec!["net.fetch".into()]);
    let direct = |input: Value| org.handle(&ctx, &*h, "fetch", input).unwrap_err();
    let missing = direct(json!({}));
    let null = direct(json!({"url":null}));
    let mistyped = direct(json!({"url":42}));
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = direct(json!({"url":"http://127.0.0.1/","timeout_ms":null}));
    assert!(e.message.contains("null"), "{}", e.message);
    let e = direct(json!({"url":"http://127.0.0.1/","max_bytes":"x"}));
    assert!(e.message.contains("string"), "{}", e.message);
}

#[test]
fn fragment_never_sent_and_bad_path_encoding_rejected() {
    let h = host();
    let (port, rx) = serve(ok_resp(b"ok"));
    let o = call(
        &h,
        json!({"url": format!("http://127.0.0.1:{port}/p?x=1#secret-frag")}),
    )
    .unwrap();
    assert_eq!(o["body"], "ok");
    let req = rx.recv().unwrap();
    assert!(
        req.starts_with("GET /p?x=1 HTTP/1.1"),
        "fragment sent: {req}"
    );
    assert!(!req.contains("secret-frag"), "fragment leaked: {req}");
    for url in [
        "http://127.0.0.1/%zz",
        "http://127.0.0.1/%2",
        "http://127.0.0.1/caf\u{e9}",
        "http://127.0.0.1/a|b",
        "http://127.0.0.1/a<b",
    ] {
        let e = call(&h, json!({"url":url})).unwrap_err();
        assert!(e.reason.contains("url"), "{url}: {}", e.reason);
    }
}

#[test]
fn hex_ipv4_authority_rejected_before_egress() {
    // inet_aton-style hex forms resolve as 127.0.0.1 in some resolvers
    // while egress sees an unrelated hostname string.
    let h = host();
    for url in [
        "http://0x7f000001/",
        "http://0x7f.0.0.1/",
        "http://127.0x1/",
    ] {
        let e = call(&h, json!({"url":url})).unwrap_err();
        assert!(
            e.reason.contains("url") && !e.reason.contains("egress"),
            "{url}: {}",
            e.reason
        );
    }
}

#[test]
fn response_header_invisibles_masked_and_schema_defaults_declared() {
    let h = host();
    let mut resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-Test: a\u{e0100}\u{3164}b\r\nConnection: close\r\n\r\n"
        .as_bytes()
        .to_vec();
    resp.extend_from_slice(b"ok");
    let (port, _rx) = serve(resp);
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/")})).unwrap();
    let headers = o["headers"].to_string();
    assert!(
        !headers.contains('\u{e0100}') && !headers.contains('\u{3164}'),
        "header invisible leaked: {headers}"
    );
    let m = ref_http_fetch::organelle().manifest();
    let props = &m.contracts[0].input_schema["properties"];
    assert_eq!(props["timeout_ms"]["default"], json!(5000), "{props}");
    assert_eq!(props["max_bytes"]["default"], json!(262144), "{props}");
    assert!(
        props["url"]["description"]
            .as_str()
            .unwrap_or("")
            .contains("http://"),
        "url scheme undeclared: {props}"
    );
    assert_eq!(
        format!("{:?}", m.contracts[0].mutation_class),
        "Some(ExternalEffect)"
    );
}
