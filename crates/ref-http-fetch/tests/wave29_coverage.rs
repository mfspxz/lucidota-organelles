use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Arc;
fn serve(resp: &'static str) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let _ = s.write_all(resp.as_bytes());
    });
    port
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
#[test]
fn missing_or_mistyped_url_rejected_as_url_error() {
    let h = host();
    for bad in [
        json!({}),
        json!({"url":42}),
        json!({"url":null}),
        json!({"url":""}),
    ] {
        let e = call(&h, bad).unwrap_err();
        assert!(e.reason.contains("url"), "{}", e.reason);
        assert!(!e.reason.contains("egress denied"), "{}", e.reason);
    }
}
#[test]
fn timeout_bounds_enforced() {
    let h = host();
    for bad in [
        json!("100"),
        json!(0),
        json!(30001),
        json!(-1),
        json!(1.5),
        json!(null),
    ] {
        let e = call(&h, json!({"url":"http://127.0.0.1:1/","timeout_ms":bad})).unwrap_err();
        assert!(e.reason.contains("timeout_ms"), "{}", e.reason);
    }
}
#[test]
fn max_bytes_bounds_enforced() {
    let h = host();
    for bad in [
        json!("10"),
        json!(0),
        json!(10000001),
        json!(-1),
        json!(null),
    ] {
        let e = call(&h, json!({"url":"http://127.0.0.1:1/","max_bytes":bad})).unwrap_err();
        assert!(e.reason.contains("max_bytes"), "{}", e.reason);
    }
}
#[test]
fn url_shape_bounds_enforced() {
    let h = host();
    let long = format!("http://127.0.0.1/{}", "x".repeat(5000));
    for bad in [
        long,
        "http://127.0.0.1/a b".into(),
        "http://127.0.0.1/\r\nX: y".into(),
        "ftp://127.0.0.1/".into(),
    ] {
        let e = call(&h, json!({"url": bad})).unwrap_err();
        assert!(e.reason.contains("url"), "{}", e.reason);
    }
}
#[test]
fn truncation_exact() {
    let port =
        serve("HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789");
    let h = host();
    let o = call(
        &h,
        json!({"url": format!("http://127.0.0.1:{port}/"), "max_bytes": 4}),
    )
    .unwrap();
    assert_eq!(o["body"], json!("0123"));
    assert_eq!(o["bytes"], json!(4));
    assert_eq!(o["truncated"], json!(true));
}
#[test]
fn status_headers_body_exact() {
    let port = serve("HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nX-Test: yes\r\nConnection: close\r\n\r\ngone");
    let h = host();
    let o = call(&h, json!({"url": format!("http://127.0.0.1:{port}/x")})).unwrap();
    assert_eq!(o["status"], json!(404));
    assert_eq!(o["body"], json!("gone"));
    assert_eq!(o["truncated"], json!(false));
    assert!(o["headers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == json!("X-Test") && x["value"] == json!("yes")));
}
