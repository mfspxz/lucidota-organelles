// Wave88: ref-time-oracle (15 tests at wave start; already hardened
// wave56, so guards are expected and labelled).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};

fn direct(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_time_oracle::organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), op, input)
}

#[test]
fn valid_semantics_preserved() {
    let out = direct("now", json!({})).unwrap();
    assert!(out["utc_iso"].as_str().unwrap().ends_with('Z'));
    assert!(out["unix_secs"].as_u64().unwrap() > 1_700_000_000);
    let tick = direct("tick", json!({})).unwrap();
    assert!(tick["monotonic_nanos"].is_u64());
}

#[test]
fn defect_unknown_field_echo_unbounded() {
    let mut input = json!({});
    input["f".repeat(5000)] = json!(1);
    let e = direct("now", input).unwrap_err();
    assert!(
        e.message.len() < 200,
        "field echo {} chars",
        e.message.len()
    );
    let mut input = json!({});
    input["g\u{1b}[31m".repeat(1000)] = json!(1);
    let e = direct("tick", input).unwrap_err();
    assert!(
        e.message.len() < 200 && !e.message.contains('\u{1b}'),
        "control echo: {:?}",
        &e.message[..e.message.len().min(80)]
    );
}

#[test]
fn defect_unknown_op_echo_unbounded() {
    let e = direct(&"o".repeat(5000), json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(e.message.len() < 200, "op echo {} chars", e.message.len());
}

#[test]
fn defect_schema_properties_undeclared() {
    let m = ref_time_oracle::organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {}",
            c.op
        );
        assert_eq!(
            c.input_schema["properties"],
            json!({}),
            "op {} properties",
            c.op
        );
    }
}

#[test]
fn guard_now_iso_and_unix_consistent() {
    // utc_iso and unix_secs must describe the same instant (single
    // clock read): the ISO seconds field equals unix_secs mod 60 and
    // the minute/hour agree within the same second boundary.
    for _ in 0..50 {
        let out = direct("now", json!({})).unwrap();
        let iso = out["utc_iso"].as_str().unwrap();
        let unix = out["unix_secs"].as_u64().unwrap();
        let iso_secs: u64 = iso[17..19].parse().unwrap();
        assert_eq!(iso_secs, unix % 60, "iso {iso} vs unix {unix}");
    }
}

#[test]
fn guard_exact_output_keys_and_tick_monotonic() {
    let org = ref_time_oracle::organelle();
    let ctx = CallContext::new("t", vec![]);
    let now = org.handle(&ctx, &*Host::new(), "now", json!({})).unwrap();
    let keys: Vec<&str> = now
        .as_object()
        .unwrap()
        .keys()
        .map(|k| k.as_str())
        .collect();
    assert_eq!(keys.len(), 2);
    assert!(keys.contains(&"utc_iso") && keys.contains(&"unix_secs"));
    let a = org.handle(&ctx, &*Host::new(), "tick", json!({})).unwrap()["monotonic_nanos"]
        .as_u64()
        .unwrap();
    let b = org.handle(&ctx, &*Host::new(), "tick", json!({})).unwrap()["monotonic_nanos"]
        .as_u64()
        .unwrap();
    assert!(b >= a);
    // Unknown op stays not_found even with malformed input shape.
    let e = direct("nope", json!(42)).unwrap_err();
    assert_eq!(e.code, "not_found");
}
