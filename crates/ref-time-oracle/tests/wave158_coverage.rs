//! Wave158 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host, Organelle};
use serde_json::{json, Value};
fn direct(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_time_oracle::organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), op, input)
}
#[test]
fn valid_semantics_preserved_wave158() {
    let out = direct("now", json!({})).unwrap();
    assert!(out["utc_iso"].as_str().unwrap().ends_with('Z'));
    assert!(out["unix_secs"].as_u64().unwrap() > 1_700_000_000);
    let org = ref_time_oracle::organelle();
    let tick = |org: &std::sync::Arc<dyn Organelle>| {
        org.handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "tick",
            json!({}),
        )
        .unwrap()["monotonic_nanos"]
            .as_u64()
            .unwrap()
    };
    let a = tick(&org);
    let b = tick(&org);
    assert!(b >= a);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let bad = format!("now\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = direct(&bad, json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    let mut v = json!({});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = direct("now", v).unwrap_err().message;
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    // No required fields: unknown field named, empty object valid,
    // present-null field is an unknown field (not a default).
    assert!(direct("now", json!({})).is_ok());
    let m = direct("now", json!({"tz": null})).unwrap_err().message;
    assert!(
        m.contains("unknown field") && m.contains("tz") && m.contains("null"),
        "{m}"
    );
    let m = direct("tick", json!({"unit": "ns"})).unwrap_err().message;
    assert!(m.contains("unknown field") && m.contains("unit"), "{m}");
}
#[test]
fn non_object_and_core_shape_named() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = direct("now", v).unwrap_err();
        assert!(
            e.message.contains("empty object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
        assert_eq!(e.code, "rejected");
    }
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_time_oracle::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "Candidate", "microsecond"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    // Extended-invisible lookalike of a real op must not dispatch.
    assert!(direct("now\u{e0100}", json!({})).is_err());
    let e = direct("tick\u{3164}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{3164}'), "{:?}", e.message);
}
