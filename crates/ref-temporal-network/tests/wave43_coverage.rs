use ref_temporal_network::handle_op;
use serde_json::json;
fn ev() -> serde_json::Value {
    json!([{"from":"a","to":"b","time":10},{"from":"a","to":"b","time":10}])
}
#[test]
fn valid_semantics_preserved() {
    // parallel duplicate events and duration default preserved
    let o = handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":"a","target":"b","start_time":0}),
    )
    .unwrap();
    assert_eq!(o["arrival_time"], json!(10.0));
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
    assert_eq!(o["reachable_count"], json!(2));
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("earliest_arrival",&json!({"events":[{"from":"a","to":"b","time":1,"duraton":5}],"source":"a","target":"b","start_time":0})).is_err());
    assert!(handle_op(
        "reachable",
        &json!({"events":ev(),"source":"a","start_time":0,"endtime":5})
    )
    .is_err());
    assert!(handle_op(
        "reachable",
        &json!({"events":ev(),"source":"a","start_time":0,"target":"b"})
    )
    .is_err());
    assert!(handle_op("earliest_arrival", &json!([])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn node_identity_rejected() {
    for bad in ["", " ", " a", "a "] {
        assert!(
            handle_op(
                "earliest_arrival",
                &json!({"events":ev(),"source":bad,"target":"b","start_time":0})
            )
            .is_err(),
            "{bad:?}"
        );
        assert!(handle_op("earliest_arrival",&json!({"events":[{"from":bad,"to":"b","time":1}],"source":"a","target":"b","start_time":0})).is_err(),"{bad:?}");
    }
}
#[test]
fn numeric_overflow_not_null() {
    // arrival = 1e308+1e308 = inf used to serialize as null with reachable=true
    assert!(handle_op("earliest_arrival",&json!({"events":[{"from":"a","to":"b","time":1e308,"duration":1e308}],"source":"a","target":"b","start_time":0})).is_err());
    // travel_time overflow
    assert!(handle_op("earliest_arrival",&json!({"events":[{"from":"a","to":"b","time":1e308}],"source":"a","target":"b","start_time":-1e308})).is_err());
    assert!(handle_op("reachable",&json!({"events":[{"from":"a","to":"b","time":1e308,"duration":1e308}],"source":"a","start_time":0})).is_err());
}
#[test]
fn negative_zero_normalized() {
    let o=handle_op("earliest_arrival",&json!({"events":[{"from":"a","to":"b","time":-0.0,"duration":-0.0}],"source":"a","target":"b","start_time":-0.0})).unwrap();
    assert_eq!(o["arrival_time"].to_string(), "0.0");
    assert_eq!(o["path"][0]["depart"].to_string(), "0.0");
    let o=handle_op("reachable",&json!({"events":[{"from":"a","to":"b","time":-0.0}],"source":"a","start_time":-0.0,"end_time":-0.0})).unwrap();
    assert_eq!(o["start_time"].to_string(), "0.0");
    assert_eq!(o["end_time"].to_string(), "0.0");
    assert_eq!(o["reachable"][0]["earliest_arrival"].to_string(), "0.0");
}
#[test]
fn unbounded_inputs_capped() {
    let events: Vec<_> = (0..100_001)
        .map(|_| json!({"from":"a","to":"b","time":1}))
        .collect();
    assert!(handle_op(
        "earliest_arrival",
        &json!({"events":events,"source":"a","target":"b","start_time":0})
    )
    .is_err());
    let long = "x".repeat(1_000_001);
    assert!(handle_op(
        "earliest_arrival",
        &json!({"events":ev(),"source":long,"target":"b","start_time":0})
    )
    .is_err());
}
