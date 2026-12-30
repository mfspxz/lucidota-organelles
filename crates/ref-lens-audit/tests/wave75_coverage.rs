use ref_lens_audit::{handle_op, manifest};
use serde_json::json;
fn cand() -> serde_json::Value {
    json!({"candidate_key":"k1","classification":"usable_now"})
}
#[test]
fn valid_semantics_preserved75() {
    let o = handle_op("report", &json!({"manifest":{"vendors":[cand()]}})).unwrap();
    assert_eq!(o["candidates"][0]["license_id"], json!("unknown"));
    assert_eq!(o["candidates"][0]["source_uri"], json!(""));
    assert_eq!(o["candidates"][0]["notes"], json!(""));
    assert_eq!(o["candidates"][0]["fast_path_compatible"], json!(false));
    assert_eq!(o["created_at"], json!(""));
    assert_eq!(o["local_reference_scan"]["hit_count"], json!(0));
    assert_eq!(o["fast_path_contract"], json!(null));
    assert_eq!(
        handle_op("enforce", &json!({"candidate":cand()})).unwrap()["findings"],
        json!([])
    );
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("enforce", vec!["candidate"]),
        ("validate_manifest", vec!["manifest"]),
        (
            "report",
            vec!["manifest", "local_hits", "root", "created_at"],
        ),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo_bounds75() {
    for (k, v) in [
        ("candidate_key", "x".repeat(4097)),
        ("family", "a\nb".to_string()),
        ("display_name", "x".repeat(4097)),
        ("license_id", "a\tb".to_string()),
        ("source_uri", "x".repeat(4097)),
    ] {
        let mut c = cand();
        c[k] = json!(v);
        assert!(
            handle_op("enforce", &json!({"candidate":c})).is_err(),
            "{k}"
        );
    }
    let man = json!({"vendors":[cand()]});
    assert!(handle_op("report", &json!({"manifest":man,"root":"x".repeat(4097)})).is_err());
    assert!(handle_op("report", &json!({"manifest":man,"created_at":"a\nb"})).is_err());
    let dup = json!({"candidate_key":"k".repeat(4000),"classification":"usable_now"});
    let e = handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":[dup.clone(),dup]}}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let mut inp = json!({"candidate":cand()});
    inp["z".repeat(5000)] = json!(1);
    assert!(handle_op("enforce", &inp).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn passthrough_and_vacuous_evidence75() {
    let man = json!({"vendors":[cand()]});
    // passthrough total-size budget
    let hits = json!(["x".repeat(600_000), "y".repeat(600_000)]);
    assert!(handle_op("report", &json!({"manifest":man,"local_hits":hits})).is_err());
    // passthrough depth budget (built iteratively, depth 200)
    let mut deep = json!(1);
    for _ in 0..200 {
        deep = json!([deep]);
    }
    assert!(handle_op("report", &json!({"manifest":man,"local_hits":[deep]})).is_err());
    let mut deep2 = json!(1);
    for _ in 0..200 {
        deep2 = json!({"a":deep2});
    }
    let man2 = json!({"vendors":[cand()],"fast_path_contract":deep2});
    assert!(handle_op("report", &json!({"manifest":man2})).is_err());
    // vacuous evidence is not evidence
    for ev in [
        json!([null]),
        json!({"a":null}),
        json!({"a":"  "}),
        json!([0, false, ""]),
    ] {
        let mut c = cand();
        c["fast_path_compatible"] = json!(true);
        c["benchmark_required"] = json!(true);
        c["benchmark_evidence"] = ev.clone();
        let o = handle_op("enforce", &json!({"candidate":c})).unwrap();
        assert!(
            o["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f == "FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE"),
            "{ev}"
        );
    }
    // substantive evidence still counts
    let mut c = cand();
    c["fast_path_compatible"] = json!(true);
    c["benchmark_required"] = json!(true);
    c["benchmark_evidence"] = json!(["bench: 12ms"]);
    assert_eq!(
        handle_op("enforce", &json!({"candidate":c})).unwrap()["findings"],
        json!([])
    );
}
#[test]
fn optional_first75() {
    let e = handle_op("report", &json!({"local_hits":"x"})).unwrap_err();
    assert!(e.message.contains("local_hits"), "{}", e.message);
    let e = handle_op("report", &json!({"root":5})).unwrap_err();
    assert!(e.message.contains("root"), "{}", e.message);
    let e = handle_op("enforce", &json!({"candidate":{"family":5}})).unwrap_err();
    assert!(e.message.contains("family"), "{}", e.message);
    let e = handle_op("enforce", &json!({"candidate":{"candidate_key":"k","classification":"bogus","benchmark_evidence":123}})).unwrap_err();
    assert!(e.message.contains("benchmark_evidence"), "{}", e.message);
}
#[test]
fn guard_property75() {
    let man = json!({"vendors":[
        {"candidate_key":"a","classification":"usable_now"},
        {"candidate_key":"b","classification":"research_only"},
        {"candidate_key":"c","classification":"usable_now"}]});
    let o = handle_op("report", &json!({"manifest":man})).unwrap();
    let total: i64 = o["summary"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_i64().unwrap())
        .sum();
    assert_eq!(total, 3);
    assert_eq!(o["summary"]["usable_now"], json!(2));
}
