//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use ref_https_transport::{is_private_host, validate, HttpsRequest, Method};
use serde_json::{json, Value};

fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_https_transport::organelle().handle(
        &CallContext::new("t", vec!["net.fetch".to_string()]),
        &*Host::new(),
        "request",
        input,
    )
}

#[test]
fn valid_semantics_preserved_wave157() {
    assert_eq!(
        validate(&HttpsRequest::get("https://example.com/path?q=1")).unwrap(),
        "https"
    );
    assert_eq!(Method::parse("post").unwrap(), Method::Post);
    assert!(validate(
        &HttpsRequest::new(Method::Post, "https://example.com/").body(b"{}".to_vec())
    )
    .is_ok());
    assert!(!is_private_host("example.com"));
    assert!(validate(&HttpsRequest::get("https://10.0.0.5/").allow_private_hosts(true)).is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    for url in [
        "https://example.com/pa\u{e0100}th",
        "https://exa\u{3164}mple.com/",
        "https://example.com/\u{2800}",
    ] {
        assert!(
            validate(&HttpsRequest::get(url)).is_err(),
            "invisible URL accepted: {url:?}"
        );
    }
    let req = HttpsRequest::get("https://example.com/").header("X-Test", "a\u{e0100}b");
    assert!(validate(&req).is_err(), "invisible header value accepted");
    // Unknown-op echo masked + U+2026 truncation.
    let bad = format!("x\u{e0100}{}", "y".repeat(100));
    let e = ref_https_transport::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            &bad,
            json!({}),
        )
        .unwrap_err();
    assert!(!e.message.contains('\u{e0100}'), "leaked {:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    let msg = |v: Value| call(v).unwrap_err().message;
    let has = |m: &str, a: &str, b: &str| assert!(m.contains(a) && m.contains(b), "{m}");
    has(&msg(json!([])), "object", "array");
    has(&msg(json!(null)), "object", "null");
    has(&msg(json!({})), "url", "missing");
    has(&msg(json!({"url":null})), "url", "null");
    has(&msg(json!({"url":7})), "url", "number");
    has(
        &msg(json!({"url":"https://example.com/","method":null})),
        "method",
        "null",
    );
    has(
        &msg(json!({"url":"https://example.com/","headers":null})),
        "headers",
        "null",
    );
    has(
        &msg(json!({"url":"https://example.com/","body_text":null})),
        "body_text",
        "null",
    );
    has(
        &msg(json!({"url":"https://example.com/","timeout_ms":"5"})),
        "timeout_ms",
        "string",
    );
    has(
        &msg(json!({"url":"https://example.com/","max_bytes":null})),
        "max_bytes",
        "null",
    );
    has(
        &msg(json!({"url":"https://example.com/","allow_http":null})),
        "allow_http",
        "null",
    );
}

#[test]
fn non_object_and_core_body_dropped_on_get() {
    // Core defect: dispatch ignored req.body for GET/HEAD/DELETE —
    // a body the caller set was silently never sent.
    for method in [Method::Get, Method::Head, Method::Delete] {
        let req = HttpsRequest::new(method, "https://example.com/").body(b"payload".to_vec());
        let err = validate(&req).unwrap_err();
        assert!(err.to_string().contains("body"), "{method:?}: {err}");
    }
    for method in [Method::Post, Method::Put, Method::Patch] {
        let req = HttpsRequest::new(method, "https://example.com/").body(b"payload".to_vec());
        assert!(validate(&req).is_ok(), "{method:?}");
    }
    // Organelle surface refuses before egress approval.
    let m = call(json!({"url":"https://example.com/","method":"GET","body_text":"x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("body"), "{m}");
}

#[test]
fn defect_ssrf_host_forms_not_classified() {
    // Percent-encoded / non-ASCII / underscore hosts are decoded or
    // mapped by WHATWG URL parsers (wasm fetch) — validate must not
    // classify a different host than the backend connects to.
    for url in [
        "https://%31%32%37.0.0.1/",
        "https://exa_mple.com/",
        "https://-example.com/",
        "https://example-.com/",
        "https://\u{ff11}\u{ff12}\u{ff17}.0.0.1/",
    ] {
        assert!(
            validate(&HttpsRequest::get(url)).is_err(),
            "confusable host accepted: {url}"
        );
    }
    // Embedded-IPv4 IPv6 forms: local-use NAT64 and 6to4.
    assert!(is_private_host("64:ff9b:1::7f00:1"), "NAT64 loopback");
    assert!(is_private_host("64:ff9b:1::a00:1"), "NAT64 RFC1918");
    assert!(is_private_host("2002:7f00:1::"), "6to4 loopback");
    assert!(is_private_host("2002:a9fe:a9fe::"), "6to4 metadata");
    assert!(!is_private_host("64:ff9b:1::808:808"), "NAT64 public");
    assert!(!is_private_host("2002:808:808::"), "6to4 public");
    assert!(validate(&HttpsRequest::get("https://[64:ff9b:1::7f00:1]/")).is_err());
    assert!(validate(&HttpsRequest::get("https://[2002:7f00:1::]/")).is_err());
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_https_transport::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("external_effect"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "body"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
