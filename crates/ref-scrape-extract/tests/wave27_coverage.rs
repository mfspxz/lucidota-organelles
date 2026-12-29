use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    // Host with no egress policy: valid requests reach egress gate and are denied there.
    let h = Host::new();
    ref_scrape_extract::organelle().handle(
        &CallContext::new("t", vec!["net.fetch".into()]),
        &*h,
        "extract",
        input,
    )
}
#[test]
fn valid_defaults_reach_egress_gate() {
    let e = call(json!({"url":"http://127.0.0.1:9/"})).unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
    let e = call(json!({"url":"http://127.0.0.1:9/","timeout_ms":1,"max_bytes":1})).unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
    let e = call(json!({"url":"http://127.0.0.1:9/","timeout_ms":30000,"max_bytes":10000000}))
        .unwrap_err();
    assert!(e.message.contains("egress"), "{}", e.message);
}
#[test]
fn missing_or_mistyped_url_rejected_before_egress() {
    for i in [
        json!({}),
        json!({"url":123}),
        json!({"url":null}),
        json!({"url":""}),
        json!({"url":"ftp://x/"}),
        json!({"url":"https://example.com/"}),
    ] {
        let e = call(i.clone()).unwrap_err();
        assert!(e.message.contains("url"), "{i} -> {}", e.message);
    }
}
#[test]
fn mistyped_or_out_of_range_timeout_rejected() {
    for t in [
        json!("5000"),
        json!(true),
        json!(null),
        json!(0),
        json!(-1),
        json!(30001),
        json!(1.5),
    ] {
        let e = call(json!({"url":"http://127.0.0.1:9/","timeout_ms":t})).unwrap_err();
        assert!(e.message.contains("timeout_ms"), "t={t} -> {}", e.message);
    }
}
#[test]
fn mistyped_or_out_of_range_max_bytes_rejected() {
    for t in [
        json!("1024"),
        json!(false),
        json!(null),
        json!(0),
        json!(-5),
        json!(10000001),
        json!(2.5),
    ] {
        let e = call(json!({"url":"http://127.0.0.1:9/","max_bytes":t})).unwrap_err();
        assert!(e.message.contains("max_bytes"), "t={t} -> {}", e.message);
    }
}
#[test]
fn huge_url_rejected() {
    let url = format!("http://127.0.0.1/{}", "x".repeat(8192));
    let e = call(json!({"url":url})).unwrap_err();
    assert!(e.message.contains("url"), "{}", e.message);
}
#[test]
fn unknown_op_not_found() {
    let h = Host::new();
    let e = ref_scrape_extract::organelle()
        .handle(&CallContext::new("t", vec![]), &*h, "nope", json!({}))
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}
