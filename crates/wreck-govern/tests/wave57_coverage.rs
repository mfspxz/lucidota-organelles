use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    wreck_govern::govern_organelle_with_key([7u8; 32]).handle(
        &CallContext::new("t", vec!["wg.canon.write".into()]),
        &*h,
        op,
        input,
    )
}
fn claim() -> Value {
    json!({"change_id":"chg-1","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x","scope":[],"claims":[],"evidence":[],"dependencies":[],"status":"PROPOSED"})
}
fn view() -> Value {
    json!({"change_id":"chg-1","files":[],"symbols":[],"invariants":[],"contracts":[],"dependencies":[]})
}
fn propose() -> Value {
    json!({"change_id":"chg-2","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"do it"})
}
#[test]
fn valid_ops_and_absent_defaults_preserved() {
    assert_eq!(
        call("propose", propose()).unwrap()["status"],
        json!("PROPOSED")
    );
    assert_eq!(call("canon_active", json!({})).unwrap(), json!([]));
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[]}})
    )
    .is_ok());
    assert_eq!(
        call("decide", json!({"claim":claim(),"view":view()})).unwrap()["outcome"],
        json!("decided")
    );
}
#[test]
fn unknown_top_level_fields_rejected_per_op() {
    let mut p = propose();
    p["admin"] = json!(true);
    assert!(call("propose", p).is_err());
    assert!(call("validate_change_id", json!({"id":"chg-2","force":true})).is_err());
    assert!(call("canon_active", json!({"junk":1})).is_err());
    assert!(call("canon_to_policy", json!({"junk":1})).is_err());
    assert!(call("canon_get", json!({"id":"R-1","junk":1})).is_err());
    // typo'd optional field must not silently fall back to the absent default
    assert!(call(
        "decide",
        json!({"claim":claim(),"view":view(),"mergedd":["chg-9"]})
    )
    .is_err());
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[]},"mergedd":[]})
    )
    .is_err());
    assert!(call("canon_insert",json!({"rule":{"id":"R-1","statement":"s","authority":"a","created":"2026-12-29"},"force":true})).is_err());
}
#[test]
fn padded_agent_task_and_blank_intent_rejected() {
    for (k, v) in [
        ("agent_id", " a1"),
        ("agent_id", "a1 "),
        ("agent_id", "a\u{0}1"),
        ("task_id", " t1"),
        ("task_id", "t1\n"),
        ("intent", ""),
        ("intent", "   "),
    ] {
        let mut p = propose();
        p[k] = json!(v);
        assert!(call("propose", p).is_err(), "{k}={v:?}");
    }
}
#[test]
fn canon_get_padded_id_and_rule_unknown_field_rejected() {
    for id in [" R-1", "R-1 ", "", "\u{0}"] {
        assert!(call("canon_get", json!({"id":id})).is_err(), "{id:?}");
    }
    let bad = json!({"rule":{"id":"R-1","statement":"s","authority":"a","created":"2026-12-29","admin":true}});
    assert!(call("canon_insert", bad).is_err());
    let padded =
        json!({"rule":{"id":" R-1","statement":"s","authority":"a","created":"2026-12-29"}});
    assert!(call("canon_insert", padded).is_err());
}
#[test]
fn merged_and_ts_noncanonical_rejected() {
    for m in [
        json!([" chg-1"]),
        json!(["chg-1 "]),
        json!([""]),
        json!(["chg-1", "chg-1"]),
        json!(["chg\n1"]),
    ] {
        assert!(
            call(
                "classify",
                json!({"a":view(),"b":view(),"policy":{"rules":[]},"merged":m.clone()})
            )
            .is_err(),
            "merged {m}"
        );
    }
    for ts in [
        " 2026-12-29T00:00:00Z",
        "2026-12-29T00:00:00Z ",
        " ",
        "2026\n",
    ] {
        assert!(
            call("decide", json!({"claim":claim(),"view":view(),"ts":ts})).is_err(),
            "ts {ts:?}"
        );
    }
}
#[test]
fn nested_unknown_fields_rejected() {
    let mut a = view();
    a["admin"] = json!(true);
    assert!(call("classify", json!({"a":a,"b":view(),"policy":{"rules":[]}})).is_err());
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[],"junk":1}})
    )
    .is_err());
    assert!(call("classify",json!({"a":view(),"b":view(),"policy":{"rules":[{"id":"r","forbidden_contract":"c","reason":"x","admin":true}]}})).is_err());
    let mut c = claim();
    c["admin"] = json!(true);
    assert!(call("decide", json!({"claim":c,"view":view()})).is_err());
    let mut v = view();
    v["junk"] = json!(1);
    assert!(call(
        "decide",
        json!({"claim":claim(),"view":view(),"in_flight":[v]})
    )
    .is_err());
}
