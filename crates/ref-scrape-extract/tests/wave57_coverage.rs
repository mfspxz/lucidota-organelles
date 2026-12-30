use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_scrape_extract::organelle().handle(
        &CallContext::new("t", vec!["net.fetch".into()]),
        &*h,
        "extract",
        input,
    )
}
#[test]
fn valid_defaults_reach_egress_gate_preserved() {
    let e = call(json!({"url":"http://127.0.0.1:9/x?y=1"})).unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
}
#[test]
fn unknown_fields_rejected_before_egress() {
    for i in [
        json!({"url":"http://127.0.0.1:9/","proxy":"http://evil/"}),
        json!({"url":"http://127.0.0.1:9/","timeout":5}),
        json!({"url":"http://127.0.0.1:9/","headers":{"Authorization":"x"}}),
    ] {
        let e = call(i.clone()).unwrap_err();
        assert!(!e.message.contains("egress"), "{i} -> {}", e.message);
    }
}
#[test]
fn userinfo_fragment_backslash_control_rejected_before_egress() {
    for u in [
        "http://user:pass@127.0.0.1:9/",
        "http://127.0.0.1:9/x#secret",
        "http://127.0.0.1:9\\x",
        "http://127.0.0.1:9/x y",
        "http://127.0.0.1:9/x\r\nInjected: 1",
        "http://127.0.0.1:9/\u{0}",
    ] {
        let e = call(json!({"url":u})).unwrap_err();
        assert!(!e.message.contains("egress"), "{u:?} -> {}", e.message);
    }
}
#[test]
fn empty_host_and_bad_port_rejected_before_egress() {
    for u in [
        "http:///x",
        "http://:9/x",
        "http://127.0.0.1:0/x",
        "http://127.0.0.1:99999/x",
        "http://127.0.0.1:abc/x",
        "http://127.0.0.1:/x",
        "http://[::1/x",
        "http://[]/x",
    ] {
        let e = call(json!({"url":u})).unwrap_err();
        assert!(!e.message.contains("egress"), "{u:?} -> {}", e.message);
    }
    // valid IPv6 literal still reaches the egress gate
    let e = call(json!({"url":"http://[::1]:9/x"})).unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
}
#[test]
fn manifest_schema_is_closed() {
    let m = ref_scrape_extract::organelle().manifest();
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}
#[test]
fn integral_float_timeout_and_max_bytes_accepted() {
    // JSON Schema "integer" admits 5000.0; the host gate accepts it, so
    // direct handle must not diverge and reject it.
    let e = call(json!({"url":"http://127.0.0.1:9/","timeout_ms":5000.0,"max_bytes":1024.0}))
        .unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
    // non-integral floats remain rejected before egress
    let e = call(json!({"url":"http://127.0.0.1:9/","timeout_ms":5000.5})).unwrap_err();
    assert!(e.message.contains("timeout_ms"), "{}", e.message);
}
