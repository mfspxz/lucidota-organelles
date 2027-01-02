//! Wave161: ref-scrape-extract 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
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
const PAGE: &[u8] = b"<html><head><title>Fixture161</title></head><body><p>Hello <a href=\"/x\">there</a> <a href=\"https://example.com/y\">ext</a></p></body></html>";
#[test]
fn valid_semantics_preserved_wave161() {
    let port = serve_once(PAGE);
    let out = call_allowed(&format!("http://127.0.0.1:{port}/p?secret=1")).unwrap();
    assert_eq!(out["title"], json!("Fixture161"));
    assert_eq!(out["links"], json!(["/x", "https://example.com/y"]));
    // Query never echoed in output url.
    assert!(!out["url"].as_str().unwrap().contains("secret"), "{out}");
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        let e = call_op(
            &format!("extract{bad}{}", "x".repeat(200)),
            json!({"url":"http://127.0.0.1/"}),
        )
        .unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("url".into(), json!("http://127.0.0.1/"));
        input.insert(format!("proxy{bad}{}", "y".repeat(200)), json!(true));
        let e = call(Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
        // Invisible in the URL itself refused before egress.
        let e = call(json!({"url": format!("http://127.0.0.1/{bad}x")})).unwrap_err();
        assert!(e.message.contains("invisible"), "{bad:?} {:?}", e.message);
    }
    // Dangerous / invisible-carrying links dropped, safe links kept.
    const LINKS: &[u8] = "<html><head><title>L</title></head><body><a href=\"/ok\">a</a><a href=\"javascript:alert(1)\">b</a><a href=\"data:text/html,x\">c</a><a href=\"/x\u{2800}y\">d</a><a href=\"java\u{200b}script:alert(1)\">e</a><a href=\"/y\u{202e}z\">f</a></body></html>".as_bytes();
    let port = serve_once(LINKS);
    let out = call_allowed(&format!("http://127.0.0.1:{port}/")).unwrap();
    assert_eq!(out["links"], json!(["/ok"]), "{out}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call(json!({})).unwrap_err().message;
    assert!(m.contains("url") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!(42), "number"),
        (json!(true), "boolean"),
        (json!([]), "array"),
    ] {
        let m = call(json!({"url": v})).unwrap_err().message;
        assert!(m.contains("url") && m.contains(word), "{m} vs {word}");
    }
    for (k, v, word) in [
        ("timeout_ms", json!(null), "null"),
        ("timeout_ms", json!("5000"), "string"),
        ("timeout_ms", json!(1.5), "number"),
        ("max_bytes", json!(null), "null"),
        ("max_bytes", json!(true), "boolean"),
    ] {
        let mut input = serde_json::Map::new();
        input.insert("url".into(), json!("http://127.0.0.1/"));
        input.insert(k.into(), v);
        let m = call(Value::Object(input)).unwrap_err().message;
        assert!(m.contains(k) && m.contains(word), "{m} vs {k}/{word}");
    }
}
#[test]
fn non_object_and_core_url_authority() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = call(v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Multibyte char crossing byte 7 panicked on url[..7] slicing.
    let e = call(json!({"url": "http:/\u{e9}x"})).unwrap_err();
    assert!(e.message.contains("http"), "{:?}", e.message);
    // Trailing junk after an IPv6 literal was accepted as authority.
    for bad_url in [
        "http://[::1]junk/",
        "http://[::1]:0/",
        "http://user@127.0.0.1/",
        "http://127.0.0.1/#frag",
    ] {
        let e = call(json!({"url": bad_url})).unwrap_err();
        assert!(!e.message.contains("egress"), "{bad_url} {:?}", e.message);
    }
}
#[test]
fn defect_manifest_description() {
    let m = serde_json::to_value(ref_scrape_extract::organelle().manifest()).unwrap();
    let c = &m["contracts"][0];
    assert_eq!(c["mutation_class"], json!("external_effect"), "{c}");
    assert!(
        c["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{c}"
    );
    assert!(
        m["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{m}"
    );
}
#[test]
fn defect_unknown_field_value_shape() {
    let e = call(json!({"url":"http://127.0.0.1/","proxy":"x"})).unwrap_err();
    assert!(
        e.message.contains("proxy") && e.message.contains("string"),
        "{:?}",
        e.message
    );
    let e = call(json!({"url":"http://127.0.0.1/","retries":3})).unwrap_err();
    assert!(
        e.message.contains("retries") && e.message.contains("number"),
        "{:?}",
        e.message
    );
}
