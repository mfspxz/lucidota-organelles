use organelle_host::{CallContext, Host};
use serde_json::json;
fn call(op: &str, input: serde_json::Value) -> Result<serde_json::Value, String> {
    let h = Host::new();
    h.register(ref_time_oracle::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    h.call(&ctx, "to", op, input)
        .map(|o| o.output)
        .map_err(|e| e.to_string())
}
#[test]
fn now_iso_shape_exact() {
    let out = call("now", json!({})).unwrap();
    let iso = out["utc_iso"].as_str().unwrap();
    assert_eq!(iso.len(), 27, "{iso}");
    let b = iso.as_bytes();
    assert_eq!(
        (b[4], b[7], b[10], b[13], b[16], b[19], b[26]),
        (b'-', b'-', b'T', b':', b':', b'.', b'Z')
    );
    let month: u32 = iso[5..7].parse().unwrap();
    let day: u32 = iso[8..10].parse().unwrap();
    let hour: u32 = iso[11..13].parse().unwrap();
    assert!(
        (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24,
        "{iso}"
    );
    assert!(out["unix_secs"].as_u64().unwrap() > 1_700_000_000);
}
#[test]
fn now_unix_nondecreasing() {
    let a = call("now", json!({})).unwrap()["unix_secs"]
        .as_u64()
        .unwrap();
    let b = call("now", json!({})).unwrap()["unix_secs"]
        .as_u64()
        .unwrap();
    assert!(b >= a && b - a <= 2, "{a} -> {b}");
}
#[test]
fn tick_advances_with_sleep() {
    let h = Host::new();
    h.register(ref_time_oracle::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    let a = h.call(&ctx, "to", "tick", json!({})).unwrap().output["monotonic_nanos"]
        .as_u64()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    let b = h.call(&ctx, "to", "tick", json!({})).unwrap().output["monotonic_nanos"]
        .as_u64()
        .unwrap();
    assert!(b > a && b - a >= 500_000, "{a} -> {b}");
}
#[test]
fn unknown_op_not_found() {
    let e = call("nope", json!({})).unwrap_err();
    assert!(e.contains("unknown op"), "{e}");
    // direct handle reports not_found code
    let ctx = CallContext::new("test", vec![]);
    let e = ref_time_oracle::organelle()
        .handle(&ctx, &*Host::new(), "nope", json!({}))
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(call("", json!({})).is_err());
    assert!(call("NOW", json!({})).is_err());
}
#[test]
fn nonobject_input_rejected() {
    for input in [
        json!(42),
        json!("now"),
        json!([1, 2]),
        json!(null),
        json!(true),
    ] {
        assert!(call("now", input.clone()).is_err(), "input={input}");
        assert!(call("tick", input).is_err());
    }
    // Wave56: extra fields are refused (input was previously ignored
    // entirely, so a typo'd field silently did nothing).
    assert!(call("now", json!({"extra": 1})).is_err());
    assert!(call("now", json!({})).is_ok());
}
#[test]
fn manifest_candidate_readonly_ops() {
    let m = ref_time_oracle::organelle().manifest();
    assert_eq!(m.name, "time-oracle");
    assert_eq!(m.codon, "to");
    let ops: Vec<&str> = m.contracts.iter().map(|c| c.op.as_str()).collect();
    assert_eq!(ops, vec!["now", "tick"]);
    let v = serde_json::to_value(&m).unwrap();
    assert_eq!(v["authority"]["declared_valence"], json!("candidate"));
    assert_eq!(v["authority"]["mutation_class"], json!("read_only"));
}
