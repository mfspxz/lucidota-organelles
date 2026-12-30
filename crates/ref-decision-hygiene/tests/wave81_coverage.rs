use ref_decision_hygiene::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved81() {
    let v = handle_op("counts", &json!({"text": "evidence plan"})).unwrap();
    assert_eq!(v["counts"]["evidence_count"], 1);
    let v = handle_op(
        "monthly",
        &json!({"rows": [{"occurred_at": "2026-01-15T10:00:00Z", "score": 100},
                          {"occurred_at": null, "score": 300}]}),
    )
    .unwrap();
    assert_eq!(v["months"][0]["month"], "2026-01");
    let v = handle_op("excerpt", &json!({"text": "a  b"})).unwrap();
    assert_eq!(v["excerpt"], "a b");
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "counts" => &["text"],
            "score" => &["counts"],
            "excerpt" => &["text", "n"],
            "monthly" | "compare_halves" => &["rows"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let mut i = json!({"text": "x"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("counts", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let mut counts = json!({});
    counts["z".repeat(5000)] = json!(1);
    assert!(
        handle_op("score", &json!({"counts": counts}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_and_mistyped_present81() {
    let e = handle_op("excerpt", &json!({"text": 7, "n": -1})).unwrap_err();
    assert!(e.message.contains('n'), "{}", e.message);
    // Mistyped score in an undated row was silently ignored by
    // compare_halves (monthly validates every row).
    assert!(handle_op(
        "compare_halves",
        &json!({"rows": [{"score": "oops"},
                          {"occurred_at": "2026-01-01", "score": 0},
                          {"occurred_at": "2026-02-01", "score": 100}]})
    )
    .is_err());
    assert!(handle_op(
        "compare_halves",
        &json!({"rows": [{"occurred_at": null, "score": 999999},
                          {"occurred_at": "2026-01-01", "score": 0},
                          {"occurred_at": "2026-02-01", "score": 100}]})
    )
    .is_err());
}
#[test]
fn timestamp_suffix_strict81() {
    for bad in [
        "2026-01-01Tgarbage",
        "2026-01-01 25:99:99",
        "2026-01-01T10:60:00Z",
        "0000-01-01",
        "2026-01-01T10:00:00ZZ",
    ] {
        assert!(
            handle_op(
                "monthly",
                &json!({"rows": [{"occurred_at": bad, "score": 0}]})
            )
            .is_err(),
            "{bad}"
        );
    }
    for good in [
        "2026-01-01",
        "2026-01-01T10:00Z",
        "2026-01-01 10:00:00",
        "2026-01-01T10:00:00+02:00",
        "2026-01",
    ] {
        assert!(
            handle_op(
                "monthly",
                &json!({"rows": [{"occurred_at": good, "score": 0}]})
            )
            .is_ok(),
            "{good}"
        );
    }
}
#[test]
fn compare_halves_chronological_sort81() {
    // String sort put the space-separated 12:00 row before the
    // T-separated 06:00 row, swapping the halves.
    let v = handle_op(
        "compare_halves",
        &json!({"rows": [{"occurred_at": "2026-01-01 12:00:00", "score": 1000},
                          {"occurred_at": "2026-01-01T06:00:00", "score": 0}]}),
    )
    .unwrap();
    assert_eq!(v["early_avg_score"], 0.0);
    assert_eq!(v["late_avg_score"], 1000.0);
    // Date-only rows sort at start of day, before timed rows that day.
    let v = handle_op(
        "compare_halves",
        &json!({"rows": [{"occurred_at": "2026-01-01T00:00:01", "score": 1000},
                          {"occurred_at": "2026-01-01", "score": 0}]}),
    )
    .unwrap();
    assert_eq!(v["early_avg_score"], 0.0);
    assert_eq!(v["late_avg_score"], 1000.0);
}
#[test]
fn guard_defaults_and_empty81() {
    let v = handle_op("monthly", &json!({"rows": []})).unwrap();
    assert_eq!(v["months"], json!([]));
    let v = handle_op(
        "compare_halves",
        &json!({"rows": [{"occurred_at": "2026-01-01", "score": 0}]}),
    )
    .unwrap();
    assert_eq!(v["available"], false);
    let v = handle_op("excerpt", &json!({"text": "x".repeat(300)})).unwrap();
    assert_eq!(v["excerpt"].as_str().unwrap().chars().count(), 260);
}
