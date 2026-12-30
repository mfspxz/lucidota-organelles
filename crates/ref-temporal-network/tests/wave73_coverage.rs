use ref_temporal_network::{handle_op, manifest};
use serde_json::json;
fn ev() -> serde_json::Value {
    json!([{"from":"a","to":"b","time":1,"duration":2},{"from":"b","to":"c","time":5}])
}
#[test]
fn valid_arrival_and_reachable() {
    let o = handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":"a","target":"c","start_time":0}),
    )
    .unwrap();
    assert_eq!(o["arrival_time"], json!(5.0));
    assert_eq!(o["hops"], json!(2));
    let o = handle_op(
        "reachable",
        &json!({"events":ev(),"source":"a","start_time":0,"end_time":10}),
    )
    .unwrap();
    assert_eq!(o["reachable_count"], json!(3));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let r = &m["contracts"][1]["input_schema"]["properties"];
    assert!(r.get("end_time").is_some());
    assert_eq!(
        m["contracts"][1]["input_schema"]["required"],
        json!(["events", "source", "start_time"])
    );
}
#[test]
fn defect_exact_integer_beyond_2pow53() {
    assert!(handle_op("earliest_arrival", &json!({"events":[{"from":"a","to":"b","time":9007199254740993u64}],"source":"a","target":"b","start_time":0})).is_err());
    assert!(handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":"a","target":"b","start_time":9007199254740993u64})
    )
    .is_err());
    assert!(handle_op(
        "reachable",
        &json!({"events":ev(),"source":"a","start_time":0,"end_time":9007199254740993u64})
    )
    .is_err());
}
#[test]
fn defect_node_identity_bounds_and_control() {
    assert!(handle_op("earliest_arrival", &json!({"events":[{"from":"a\nb","to":"b","time":1}],"source":"a","target":"b","start_time":0})).is_err());
    assert!(handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":"s".repeat(4097),"target":"b","start_time":0})
    )
    .is_err());
}
#[test]
fn defect_mistyped_scalars_not_masked_by_events() {
    let e = handle_op("reachable", &json!({"end_time":"x"})).unwrap_err();
    assert!(e.message.contains("end_time"), "{}", e.message);
    let e = handle_op("earliest_arrival", &json!({"start_time":"x"})).unwrap_err();
    assert!(e.message.contains("start_time"), "{}", e.message);
    let e = handle_op(
        "earliest_arrival",
        &json!({"events":"x","source":7,"target":"b","start_time":0}),
    )
    .unwrap_err();
    assert!(e.message.contains("source"), "{}", e.message);
}
#[test]
fn guard_same_node_and_absent_end() {
    let o = handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":"a","target":"a","start_time":3}),
    )
    .unwrap();
    assert_eq!(o["reachable"], json!(true));
    assert_eq!(o["travel_time"], json!(0.0));
    let o = handle_op(
        "reachable",
        &json!({"events":ev(),"source":"a","start_time":0}),
    )
    .unwrap();
    assert_eq!(o["end_time"], json!(null));
}
