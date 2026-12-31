use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::io::{Read, Write};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    call_op("extract", input)
}
fn call_op(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_scrape_extract::organelle().handle(
        &CallContext::new("t", vec!["net.fetch".into()]),
        &*h,
        op,
        input,
    )
}
const PAGE: &[u8] = b"<html><head><title>Fixture91</title></head><body><p>Hello <a href=\"/x\">there</a></p></body></html>";
fn serve_once() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            PAGE.len()
        );
        let _ = s.write_all(resp.as_bytes());
        let _ = s.write_all(PAGE);
    });
    port
}
fn call_allowed(url: &str) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
    ref_scrape_extract::organelle().handle(
        &CallContext::new("t", vec!["net.fetch".into()]),
        &*h,
        "extract",
        json!({"url": url}),
    )
}
#[test]
fn valid_extract_preserved_wave91() {
    let port = serve_once();
    let out = call_allowed(&format!("http://127.0.0.1:{port}/")).unwrap();
    assert_eq!(out["title"], json!("Fixture91"));
    assert_eq!(out["links"], json!(["/x"]));
}
#[test]
fn unknown_op_and_field_echoes_bounded_masked() {
    let e = call_op(
        &format!("extract\u{1}{}", "x".repeat(5000)),
        json!({"url": "http://127.0.0.1/"}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{1}'), "{:?}", e.message);
    let mut input = serde_json::Map::new();
    input.insert("url".into(), json!("http://127.0.0.1/"));
    input.insert(format!("evil\u{202e}{}", "y".repeat(5000)), json!(2));
    let e = call(Value::Object(input)).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
}
#[test]
fn noncanonical_hostname_rejected_before_egress() {
    for u in [
        "http://bad_host.example/",
        "http://a..b.example/",
        "http://-bad.example/",
        "http://bad-.example/",
        "http://example.com./",
        "http://%31%32%37.0.0.1/",
        "http://exa\u{200b}mple.com/",
        "http://example.com/\u{202e}evil",
    ] {
        let e = call(json!({"url": u})).unwrap_err();
        assert!(
            e.message.contains("url host") && !e.message.contains("egress"),
            "{u:?} -> {}",
            e.message
        );
    }
    let long_label = format!("http://{}.example/", "a".repeat(64));
    let e = call(json!({"url": long_label})).unwrap_err();
    assert!(e.message.contains("url host"), "{}", e.message);
}
#[test]
fn noncanonical_ipv4_and_port_rejected_before_egress() {
    for u in [
        "http://0177.0.0.1/",
        "http://999.1.1.1/",
        "http://1.2.3/",
        "http://127.0.0.1:080/",
        "http://127.0.0.1:00080/",
    ] {
        let e = call(json!({"url": u})).unwrap_err();
        assert!(
            e.message.contains("canonical") && !e.message.contains("egress"),
            "{u:?} -> {}",
            e.message
        );
    }
}
#[test]
fn invalid_ipv6_literal_rejected_before_egress() {
    for u in [
        "http://[:::]/",
        "http://[12345::]/",
        "http://[1:2:3:4:5:6:7:8:9]/",
        "http://[::ffff:999.1.1.1]/",
        "http://[fe80::1%25eth0]/",
    ] {
        let e = call(json!({"url": u})).unwrap_err();
        assert!(
            e.message.contains("url host") && !e.message.contains("egress"),
            "{u:?} -> {}",
            e.message
        );
    }
    // Valid IPv6 literal still reaches the egress gate.
    let e = call(json!({"url": "http://[::1]:9/x"})).unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
}
#[test]
fn query_without_slash_is_a_valid_url() {
    // Authority ends at '?' too: http://host?x=1 was parsed with the
    // query inside the host, so a valid URL never reached the fetch.
    let port = serve_once();
    let out = call_allowed(&format!("http://127.0.0.1:{port}?x=1")).unwrap();
    assert_eq!(out["title"], json!("Fixture91"));
}
