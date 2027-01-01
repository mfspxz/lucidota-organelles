// Wave122: ref-https-transport (20 tests at wave start).
use organelle_host::{CallContext, Host};
use ref_https_transport::{is_private_host, validate, HttpsRequest, Method};
use serde_json::{json, Value};

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        validate(&HttpsRequest::get("https://example.com/path?q=1")).unwrap(),
        "https"
    );
    assert_eq!(
        validate(&HttpsRequest::get("https://user@example.com:8443/")).unwrap(),
        "https"
    );
    assert!(!is_private_host("example.com"));
    assert!(!is_private_host("8.8.8.8"));
    assert_eq!(Method::parse("post").unwrap(), Method::Post);
}

#[test]
fn defect_url_authority_not_canonicalized() {
    // WHATWG URL parsing treats '\' as '/' for special schemes:
    // https://127.0.0.1\@example.com/ has host 127.0.0.1 in the
    // backend, but validate() split the authority on '/' only,
    // stripped userinfo at '@', and classified example.com.
    for url in [
        "https://127.0.0.1\\@example.com/",
        "https://example.com\\@127.0.0.1/",
        "https://exa mple.com/",
        "https://example.com\t@127.0.0.1/",
        "https://example.com/\r\nInjected: 1",
    ] {
        assert!(
            validate(&HttpsRequest::get(url)).is_err(),
            "confusable URL accepted: {url:?}"
        );
    }
    // Non-numeric / zero / out-of-range / leading-zero ports and
    // malformed IPv6 brackets also passed validate() and only
    // failed (or were reinterpreted) in the backend.
    for url in [
        "https://example.com:abc/",
        "https://example.com:0/",
        "https://example.com:99999/",
        "https://example.com:0443/",
        "https://example.com:/",
        "https://[example.com]/",
        "https://[2606:4700:4700::1111]junk/",
        "https://[2606:4700:4700::1111",
        "https://example..com/",
    ] {
        assert!(
            validate(&HttpsRequest::get(url)).is_err(),
            "bad authority accepted: {url}"
        );
    }
    assert!(validate(&HttpsRequest::get("https://[2606:4700:4700::1111]:8443/")).is_ok());
    assert!(validate(&HttpsRequest::get("https://example.com./")).is_ok());
}

#[test]
fn defect_ipv4_mapped_ipv6_private_not_classified() {
    // IPv4-mapped / compatible IPv6 forms of private addresses
    // were classified public: the SSRF guard only checked
    // loopback/ULA/link-local segment prefixes.
    for host in [
        "::ffff:127.0.0.1",
        "::ffff:7f00:1",
        "::ffff:10.0.0.5",
        "::ffff:a9fe:a9fe",
        "::127.0.0.1",
        "64:ff9b::a9fe:a9fe",
    ] {
        assert!(is_private_host(host), "{host} classified public");
        assert!(
            validate(&HttpsRequest::get(format!("https://[{host}]/"))).is_err(),
            "mapped private host accepted: {host}"
        );
    }
    assert!(!is_private_host("::ffff:8.8.8.8"));
}

#[test]
fn defect_error_echoes_unbounded_and_credential_leak() {
    // Errors cloned the whole URL (userinfo password included),
    // the whole unsupported method, and the whole header name.
    let e = validate(&HttpsRequest::get(format!(
        "http://user:s3cret-{}@example.com/",
        "p".repeat(5000)
    )))
    .unwrap_err()
    .to_string();
    assert!(e.len() < 200, "url echo {} chars", e.len());
    assert!(!e.contains("s3cret"), "credential echoed: {e}");
    let e = Method::parse(&format!("M{}", "x".repeat(5000)))
        .unwrap_err()
        .to_string();
    assert!(e.len() < 200, "method echo {} chars", e.len());
    let e = validate(
        &HttpsRequest::get("https://example.com/")
            .header(format!("X Bad {}", "y".repeat(5000)), "v"),
    )
    .unwrap_err()
    .to_string();
    assert!(e.len() < 200, "header echo {} chars", e.len());
}

#[test]
fn defect_header_token_value_and_count_unbounded() {
    // Header names accepted non-token punctuation; values accepted
    // C0/DEL controls other than CR/LF/NUL; count was unbounded.
    for (name, value) in [
        ("X(Bad)", "v"),
        ("X<Bad>", "v"),
        ("X@Bad", "v"),
        ("X-Good", "v\u{1b}[31m"),
        ("X-Good", "v\u{7f}"),
        ("X-Good", "v\u{1}"),
    ] {
        let req = HttpsRequest::get("https://example.com/").header(name, value);
        assert!(
            validate(&req).is_err(),
            "header {name:?}: {value:?} accepted"
        );
    }
    // HTAB in a value and ordinary token names stay valid.
    assert!(validate(&HttpsRequest::get("https://example.com/").header("X-Good", "a\tb")).is_ok());
    let mut req = HttpsRequest::get("https://example.com/");
    for i in 0..513 {
        req.headers.push((format!("X-H{i}"), "v".to_string()));
    }
    assert!(validate(&req).is_err(), "513 headers accepted");
}

#[test]
fn defect_organelle_mistyped_unknown_fields_and_open_schema() {
    // Direct handle silently defaulted mistyped fields (method
    // 123 -> GET, headers dropped, timeout/max_bytes ignored),
    // ignored unknown fields, and enforced none of the schema
    // bounds; the schema itself was open with untyped headers.
    let h = Host::new();
    h.set_egress_policy(
        organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).expect("allowlist parses"),
    );
    let ctx = CallContext::new("test", vec!["net.fetch".to_string()]);
    let direct =
        |input: Value| ref_https_transport::organelle().handle(&ctx, &*h, "request", input);
    // allow_http stays false, so nothing connects: before the fix
    // these all reached the scheme refusal with defaults applied;
    // after it they must fail naming the offending field.
    for (input, needle) in [
        (
            json!({"url": "http://127.0.0.1:9/", "method": 123}),
            "method",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "headers": []}),
            "headers",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "headers": {"X-A": 1}}),
            "headers",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "body_text": 1}),
            "body_text",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "timeout_ms": "x"}),
            "timeout_ms",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "timeout_ms": 0}),
            "timeout_ms",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "timeout_ms": 300001}),
            "timeout_ms",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "max_bytes": 0}),
            "max_bytes",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "max_bytes": 67108865}),
            "max_bytes",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "allow_http": "yes"}),
            "allow_http",
        ),
        (
            json!({"url": "http://127.0.0.1:9/", "extra": 1}),
            "unknown field",
        ),
        (json!({"method": "GET"}), "url"),
    ] {
        let e = direct(input.clone()).unwrap_err();
        assert!(
            e.message.contains(needle),
            "input {input}: error {:?} does not name {needle}",
            e.message
        );
    }
    let e = ref_https_transport::organelle()
        .handle(&ctx, &*h, &"o".repeat(5000), json!({}))
        .unwrap_err();
    assert!(e.message.len() < 200, "op echo {} chars", e.message.len());
    let m = ref_https_transport::organelle().manifest();
    let schema = &m.contracts[0].input_schema;
    assert_eq!(schema["additionalProperties"], json!(false));
    assert_eq!(
        schema["properties"]["headers"]["additionalProperties"]["type"],
        json!("string")
    );
    assert!(schema["properties"]["url"].get("maxLength").is_some());
    assert!(schema["properties"]["body_text"].get("maxLength").is_some());
}
