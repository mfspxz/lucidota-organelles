use ref_omni_sprint::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op(
        "seismic",
        &json!({"root":"r","rows":[{"item_uuid":"a","parent_uuid":"r"}]}),
    )
    .unwrap();
    assert_eq!(v["status"], json!("FACT_SEISMIC_PROPAGATED"));
    let v = handle_op(
        "seismic",
        &json!({"root":"r","rows":[],"table_missing":true}),
    )
    .unwrap();
    assert_eq!(v["status"], json!("MISSING_TABLE"));
    let v = handle_op("triad", &json!({"compiled_at":"t","claims":[]})).unwrap();
    assert_eq!(v["status"], json!("EMPTY"));
    let v = handle_op("triad", &json!({"compiled_at":"t","claims":[
        {"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,"raw_evidence":"  alpha "}]})).unwrap();
    assert!(v["lines"][5]
        .as_str()
        .unwrap()
        .ends_with("EVIDENCE_RAW: alpha"));
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("seismic", vec!["rows", "root", "table_missing"]),
        ("triage", vec!["events"]),
        ("triad", vec!["claims", "compiled_at", "table_missing"]),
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
fn identity_and_echo77() {
    let long = "x".repeat(4097);
    assert!(handle_op(
        "seismic",
        &json!({"root":"r","rows":[{"item_uuid":long,"parent_uuid":"r"}]})
    )
    .is_err());
    assert!(handle_op(
        "seismic",
        &json!({"root":"r","rows":[{"item_uuid":"a\tb","parent_uuid":"r"}]})
    )
    .is_err());
    assert!(handle_op("triage", &json!({"events":[{"voronoi_cell_id":long}]})).is_err());
    assert!(handle_op(
        "triad",
        &json!({"compiled_at":long,"claims":[
        {"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,"raw_evidence":"x"}]})
    )
    .is_err());
    assert!(handle_op("triad", &json!({"compiled_at":"t","claims":[
        {"candidate_timestamp":"t1\tforged","evidence_source":"s","trust_weight":0.5,"raw_evidence":"x"}]})).is_err());
    let mut i = json!({"events":[]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("triage", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn total_char_budget77() {
    let rows: Vec<serde_json::Value> = (0..300)
        .map(|i| json!({"item_uuid":format!("n{i:04}{}", "x".repeat(3995)),"parent_uuid":"r"}))
        .collect();
    assert!(handle_op("seismic", &json!({"root":"r","rows":rows})).is_err());
    let events: Vec<serde_json::Value> = (0..300)
        .map(|i| json!({"voronoi_cell_id":format!("c{i:04}{}", "x".repeat(3995))}))
        .collect();
    assert!(handle_op("triage", &json!({"events":events})).is_err());
    let claims: Vec<serde_json::Value> = (0..300)
        .map(|i| {
            json!({"candidate_timestamp":format!("t{i:04}{}", "x".repeat(3995)),
               "evidence_source":"s","trust_weight":0.5,"raw_evidence":"x"})
        })
        .collect();
    assert!(handle_op("triad", &json!({"compiled_at":"t","claims":claims})).is_err());
}
#[test]
fn vacuous_bypass77() {
    assert!(handle_op(
        "seismic",
        &json!({"root":"r","rows":[{"parent_uuid":"r"}],"table_missing":true})
    )
    .is_err());
    assert!(handle_op("seismic", &json!({"root":42,"rows":[]})).is_err());
    assert!(handle_op(
        "triad",
        &json!({"compiled_at":"t","claims":["nope"],"table_missing":true})
    )
    .is_err());
    assert!(handle_op("triad", &json!({"compiled_at":42,"claims":[]})).is_err());
    assert!(handle_op(
        "triad",
        &json!({"compiled_at":42,"claims":[],"table_missing":true})
    )
    .is_err());
}
#[test]
fn guard_property77() {
    let v = handle_op(
        "seismic",
        &json!({"root":"r","rows":[
        {"item_uuid":"a","parent_uuid":"r","detail":{"epistemic_flag":"FACT"}}]}),
    )
    .unwrap();
    for (_, vel) in v["wavefront_velocities"].as_object().unwrap() {
        let x = vel.as_f64().unwrap();
        assert!(x > 0.0 && x <= 1.0, "{x}");
    }
    let v = handle_op(
        "triage",
        &json!({"events":[{"voronoi_cell_id":"c","epistemic_flag":"BULLSHIT"}]}),
    )
    .unwrap();
    assert_eq!(v["pressure_cells"], json!({"c":10}));
}
