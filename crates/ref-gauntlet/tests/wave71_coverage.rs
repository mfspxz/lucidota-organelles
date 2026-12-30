//! Wave71: closed schemas, result subfields, leaderboard payload, order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_gauntlet::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let d = handle_op(
        "decision",
        &json!({"result":{"score":9,"gen":2,"name":"alpha","novelty":8,"verdict":"ok"}}),
    )
    .unwrap();
    assert_eq!(d["dst"], "gen2_alpha");
    let l=handle_op("leaderboard",&json!({"results":[{"score":9,"name":"a"},{"score":5,"name":"b"}],"generated_at":"2026-12-29"})).unwrap();
    assert_eq!(l["survival_rate"], "50.0%");
    assert_eq!(l["top_10"][0]["name"], "a");
    let p = handle_op("parse_response", &json!({"content":"{\"score\":7}"})).unwrap();
    assert_eq!(p["ok"], true);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert!(m.contracts[3].input_schema["properties"]
        .get("generated_at")
        .is_some());
    assert_eq!(
        m.contracts[3].input_schema["properties"]["results"]["maxItems"],
        100000
    );
}
#[test]
fn decision_validates_subfields_and_name_bound() {
    for r in [
        json!({"score":9,"gen":1,"name":"x".repeat(4097)}),
        json!({"score":3,"gen":"2","name":"a"}),
        json!({"score":3,"gen":1,"name":7}),
        json!({"score":9,"gen":1,"name":"a","novelty":99}),
        json!({"score":9,"gen":1,"name":"a","verdict":42}),
        json!({"score":9,"gen":1,"name":"a","bright_spot":42}),
    ] {
        assert!(handle_op("decision", &json!({"result":r})).is_err());
    }
    // Loser without gen/name stays valid (pinned).
    assert!(handle_op("decision", &json!({"result":{"score":5}})).is_ok());
}
#[test]
fn leaderboard_validates_entries_and_stamp() {
    for inp in [
        json!({"results":[{"score":9,"is_survivor":false}]}),
        json!({"results":[{"score":3,"is_survivor":true}]}),
        json!({"results":[{"score":9,"novelty":99}]}),
        json!({"results":[{"score":9,"note":"x".repeat(5000)}]}),
        json!({"results":[],"generated_at":" 2026-12-29 "}),
        json!({"results":[],"generated_at":"x".repeat(4097)}),
    ] {
        assert!(handle_op("leaderboard", &inp).is_err(), "{inp}");
    }
}
#[test]
fn mistyped_optional_not_masked_by_results() {
    let e = handle_op("leaderboard", &json!({"generated_at":7})).unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
    let e = handle_op("leaderboard", &json!({"results":"x","generated_at":7})).unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
}
#[test]
fn guard_stable_sort_and_empty_rate() {
    let l = handle_op(
        "leaderboard",
        &json!({"results":[{"score":7,"name":"c"},{"score":7,"name":"d"}]}),
    )
    .unwrap();
    assert_eq!(l["top_10"][0]["name"], "c");
    assert_eq!(l["top_10"][1]["name"], "d");
    assert_eq!(
        handle_op("leaderboard", &json!({"results":[]})).unwrap()["survival_rate"],
        "0.0%"
    );
}
