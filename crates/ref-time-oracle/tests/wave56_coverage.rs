// Wave56: ref-time-oracle (9 tests / 129 LOC at wave start). The op
// handlers ignored `input` entirely: unknown/typo'd fields and
// non-object inputs were silently accepted on direct handle (the host
// schema gate is bypassable direct). One defect class, split by op.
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
    // Same organelle instance: tick is monotonic per instance.
    let org = ref_time_oracle::organelle();
    let ctx = CallContext::new("t", vec![]);
    let a = org.handle(&ctx, &*Host::new(), "tick", json!({})).unwrap()["monotonic_nanos"]
        .as_u64()
        .unwrap();
    let b = org.handle(&ctx, &*Host::new(), "tick", json!({})).unwrap()["monotonic_nanos"]
        .as_u64()
        .unwrap();
    assert!(b >= a);
    let e = direct("nope", json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_field_now_rejected() {
    for bad in [
        json!({"extra": 1}),
        json!({"format": "iso"}),
        json!({"timezone": "UTC"}),
        json!({"now": true}),
    ] {
        assert!(direct("now", bad.clone()).is_err(), "now {bad}");
    }
    // Host path must refuse too, not just direct handle.
    let h = Host::new();
    h.register(ref_time_oracle::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    assert!(h.call(&ctx, "to", "now", json!({"extra": 1})).is_err());
}

#[test]
fn unknown_field_tick_rejected() {
    for bad in [
        json!({"extra": 1}),
        json!({"unit": "nanos"}),
        json!({"since": 0}),
    ] {
        assert!(direct("tick", bad.clone()).is_err(), "tick {bad}");
    }
    let h = Host::new();
    h.register(ref_time_oracle::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    assert!(h.call(&ctx, "to", "tick", json!({"unit": "ms"})).is_err());
}

#[test]
fn nonobject_input_now_rejected_direct() {
    for bad in [
        json!(42),
        json!("now"),
        json!([1, 2]),
        json!(null),
        json!(true),
    ] {
        assert!(direct("now", bad.clone()).is_err(), "now {bad}");
    }
}

#[test]
fn nonobject_input_tick_rejected_direct() {
    for bad in [
        json!(42),
        json!("tick"),
        json!([1, 2]),
        json!(null),
        json!(true),
    ] {
        assert!(direct("tick", bad.clone()).is_err(), "tick {bad}");
    }
}

#[test]
fn manifest_schema_closed_to_extra_fields() {
    let m = ref_time_oracle::organelle().manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {} schema open to extra fields",
            c.op
        );
    }
}
