// Wave125: ref-scrape-extract 22 -> 28. 1 valid + 5 defect.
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
fn serve_once(page: &'static [u8]) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let _ = s.read(&mut buf);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            page.len()
        );
        let _ = s.write_all(resp.as_bytes());
        let _ = s.write_all(page);
    });
    port
}
const PAGE: &[u8] = b"<html><head><title>Fixture125</title></head><body><p>Hello <a href=\"/x\">there</a></p></body></html>";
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
fn valid_extract_preserved_wave125() {
    let port = serve_once(PAGE);
    let out = call_allowed(&format!("http://127.0.0.1:{port}/")).unwrap();
    assert_eq!(out["title"], json!("Fixture125"));
    assert!(out["text"].as_str().unwrap().contains("Hello"));
}
#[test]
fn defect_echo_extended_invisible_and_marker() {
    let e = call_op(
        &format!("extract\u{fe0f}{}", "x".repeat(5000)),
        json!({"url": "http://127.0.0.1/"}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{fe0f}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
    let mut input = serde_json::Map::new();
    input.insert("url".into(), json!("http://127.0.0.1/"));
    input.insert(format!("evil\u{e0001}{}", "y".repeat(5000)), json!(2));
    let e = call(Value::Object(input)).unwrap_err();
    assert!(
        !e.message.contains('\u{e0001}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn defect_caller_errors_rejected_and_distinct() {
    let e = call(json!({})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = call(json!({"url": 42})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("string"), "{}", e.message);
    let e = call(json!({"url": "https://127.0.0.1/"})).unwrap_err();
    assert_eq!(e.code, "rejected", "{}", e.message);
    let e = call(json!({"url": "http://127.0.0.1/", "timeout_ms": "fast"})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("timeout_ms"), "{}", e.message);
    let e = call(json!({"url": "http://127.0.0.1/", "max_bytes": 0})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("max_bytes"), "{}", e.message);
    let e = call(json!({"url": "http://127.0.0.1/", "bogus": 1})).unwrap_err();
    assert_eq!(e.code, "rejected", "{}", e.message);
    let e = call(json!([1])).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("object"), "{}", e.message);
}
#[test]
fn defect_url_canonical_scheme_host_and_percent() {
    // Scheme/host are case-insensitive; uppercase was refused outright.
    let port = serve_once(PAGE);
    let out = call_allowed(&format!("HTTP://127.0.0.1:{port}/")).unwrap();
    assert_eq!(out["title"], json!("Fixture125"));
    assert!(
        out["url"].as_str().unwrap().starts_with("http://"),
        "{}",
        out["url"]
    );
    // Invalid percent-encoding and raw non-ASCII reached the wire.
    for u in [
        "http://127.0.0.1/%zz",
        "http://127.0.0.1/%2",
        "http://127.0.0.1/café",
        "http://127.0.0.1/?q=café",
        "http://127.0.0.1/\u{7f}",
    ] {
        let e = call(json!({"url": u})).unwrap_err();
        assert!(
            e.message.contains("url") && !e.message.contains("egress"),
            "{u:?} -> {}",
            e.message
        );
    }
    // Manifest schema had no maxLength matching the handler's 8192 cap.
    let m = ref_scrape_extract::organelle().manifest();
    let mj = serde_json::to_value(&m).unwrap();
    assert_eq!(
        mj["contracts"][0]["input_schema"]["properties"]["url"]["maxLength"],
        json!(8192)
    );
}
#[test]
fn defect_output_url_redacts_query_secret() {
    // The output echoed the caller URL whole, query secret included.
    let port = serve_once(PAGE);
    let out = call_allowed(&format!("http://127.0.0.1:{port}/p?token=SECRET125&x=1")).unwrap();
    assert!(
        !out["url"].as_str().unwrap().contains("SECRET125"),
        "{}",
        out["url"]
    );
    assert!(
        !out["url"].as_str().unwrap().contains("token="),
        "{}",
        out["url"]
    );
    assert!(
        out["url"].as_str().unwrap().contains("/p"),
        "{}",
        out["url"]
    );
}
#[test]
fn defect_links_filtered_and_capped() {
    // Links were returned raw incl. dangerous schemes; relative links
    // stay raw (pinned equivalence semantics), javascript:/data: dropped.
    const LINKS: &[u8] = b"<html><head><title>L</title></head><body>\
        <a href=\"/x\">a</a><a href=\"javascript:alert(1)\">b</a>\
        <a href=\"data:text/html,hi\">c</a><a href=\"https://example.com/z\">d</a>\
        <a href=\"//127.0.0.1/y\">e</a><a href=\"rel/page\">f</a></body></html>";
    let port = serve_once(LINKS);
    let out = call_allowed(&format!("http://127.0.0.1:{port}/dir/index")).unwrap();
    let links: Vec<&str> = out["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(links.contains(&"/x"), "{links:?}");
    assert!(links.contains(&"https://example.com/z"), "{links:?}");
    assert!(links.contains(&"//127.0.0.1/y"), "{links:?}");
    assert!(links.contains(&"rel/page"), "{links:?}");
    assert!(
        links
            .iter()
            .all(|l| !l.starts_with("javascript:") && !l.starts_with("data:")),
        "{links:?}"
    );
}
