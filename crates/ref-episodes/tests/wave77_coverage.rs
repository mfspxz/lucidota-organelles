use ref_episodes::{handle_op, manifest, mine_episodes, EpisodeConfig, Event};
use serde_json::json;
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op("mine", &json!({"events":[],"type_names":["A"]})).unwrap();
    assert_eq!(v["episodes"], json!([]));
    assert_eq!(v["total_windows"], json!(0));
    let v = handle_op("mine", &json!({"events":[[0,0],[1,1]],"type_names":["A","B"],"window_days":1,"min_support":1,"max_len":2})).unwrap();
    assert_eq!(v["episodes"].as_array().unwrap().len(), 3);
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        for k in [
            "events",
            "type_names",
            "window_days",
            "min_support",
            "max_len",
        ] {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo77() {
    assert!(handle_op(
        "mine",
        &json!({"events":[],"type_names":["x".repeat(4097)]})
    )
    .is_err());
    assert!(handle_op("mine", &json!({"events":[],"type_names":["A\nB"]})).is_err());
    let mut i = json!({"events":[],"type_names":["A"]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("mine", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn shape_and_optional_first77() {
    let e = handle_op(
        "mine",
        &json!({"events":"x","type_names":"y","window_days":"z"}),
    )
    .unwrap_err();
    assert!(e.message.contains("window_days"), "{}", e.message);
    let e = handle_op(
        "mine",
        &json!({"events":[],"type_names":vec![json!(42);33]}),
    )
    .unwrap_err();
    assert!(e.message.contains("1..32"), "{}", e.message);
    let mut events = vec![json!(["x", 0])];
    events.extend((0..100_000).map(|_| json!([0, 0])));
    let e = handle_op("mine", &json!({"events":events,"type_names":["A"]})).unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
}
#[test]
fn candidate_budget_and_direct_guard77() {
    // geometric candidate/output count 7+49+...+7^6 = 137256 > 100000,
    // although top-level 7^6 = 117649 was under the old 1000000 cap
    let names: Vec<String> = (0..7).map(|i| format!("T{i}")).collect();
    let mut events = Vec::new();
    for rep in 0..6 {
        for t in 0..7 {
            events.push(json!([rep * 7 + t, t]));
        }
    }
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":names,"window_days":1,"min_support":1,"max_len":6})
    )
    .is_err());
    // direct API: type_idx >= 32 overflowed the u32 presence-mask shift
    let cfg = EpisodeConfig {
        window_days: 1,
        min_support: 1,
        max_len: 1,
    };
    let (eps, total) = mine_episodes(
        &[Event {
            epoch_secs: 0,
            type_idx: 40,
            tz_unknown: false,
        }],
        &["A".to_string()],
        &cfg,
    );
    assert!(eps.is_empty() && total == 0);
}
#[test]
fn guard_property77() {
    let v = handle_op("mine", &json!({"events":[[0,0],[86400,0]],"type_names":["A"],"window_days":1,"min_support":1,"max_len":1})).unwrap();
    for e in v["episodes"].as_array().unwrap() {
        let f = e["support_frac"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&f));
        assert!(e["support"].as_u64().unwrap() <= v["total_windows"].as_u64().unwrap());
    }
}
