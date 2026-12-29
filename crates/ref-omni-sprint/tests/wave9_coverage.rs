use ref_omni_sprint::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn row(u: &str, v: &str, flag: &str) -> serde_json::Value {
    json!({"item_uuid":u,"parent_uuid":v,"detail":{"epistemic_flag":flag}})
}
#[test]
fn seismic_chain_exact() {
    let v = handle_op(
        "seismic",
        &json!({"root":"r","rows":[row("a","r","FACT"),row("b","a","FACT")]}),
    )
    .unwrap();
    assert_eq!(v["status"], json!("FACT_SEISMIC_PROPAGATED"));
    assert_eq!(v["links_evaluated"], json!(3));
    close(v["wavefront_velocities"]["r"].as_f64().unwrap(), 1.0);
    close(v["wavefront_velocities"]["a"].as_f64().unwrap(), 1.0);
    close(v["wavefront_velocities"]["b"].as_f64().unwrap(), 0.5);
}
#[test]
fn seismic_shortest_stress_not_first_bfs() {
    // direct r-a impedance 100, but r-b-a stress 2: velocity must be 0.5, not 0.01
    let v = handle_op(
        "seismic",
        &json!({"root":"r","rows":[
        row("a","r","SURE_MAYBE"), row("b","r","FACT"), row("a","b","FACT")]}),
    )
    .unwrap();
    close(v["wavefront_velocities"]["a"].as_f64().unwrap(), 0.5);
    close(v["wavefront_velocities"]["b"].as_f64().unwrap(), 1.0);
    assert_eq!(
        handle_op("seismic", &json!({"root":"r","rows":[]})).unwrap()["status"],
        json!("EMPTY")
    );
    assert_eq!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row("a","r","FACT")],"table_missing":true})
        )
        .unwrap()["status"],
        json!("MISSING_TABLE")
    );
}
#[test]
fn triage_exact() {
    let mut ev = vec![];
    for _ in 0..6 {
        ev.push(json!({"voronoi_cell_id":"hot","epistemic_flag":"BULLSHIT"}));
    }
    ev.push(json!({"voronoi_cell_id":"cold","epistemic_flag":"POSSIBLE"}));
    ev.push(json!({"voronoi_cell_id":"cold","epistemic_flag":"FACT"}));
    let v = handle_op("triage", &json!({"events":ev})).unwrap();
    assert_eq!(v["pressure_cells"], json!({"cold":2,"hot":60}));
    assert_eq!(v["high_pressure_bottlenecks_bypassed"], json!(["hot"]));
    assert_eq!(v["total_pressure_cells_tracked"], json!(2));
}
#[test]
fn triad_exact() {
    let v = handle_op("triad", &json!({"compiled_at":"2026-12-29T00:00:00Z","claims":[
        {"candidate_timestamp":"t1","evidence_source":"s1","trust_weight":0.99,"raw_evidence":"  alpha "},
        {"candidate_timestamp":"t2","evidence_source":"s2","trust_weight":0.8,"raw_evidence":"beta"},
        {"candidate_timestamp":"t3","evidence_source":"s3","trust_weight":0.5,"raw_evidence":"gamma"}]})).unwrap();
    assert_eq!(v["lines_compiled"], json!(8));
    assert!(v["lines"][5]
        .as_str()
        .unwrap()
        .contains("EPISTEMIC_FLAG: FACT"));
    assert!(v["lines"][5]
        .as_str()
        .unwrap()
        .ends_with("EVIDENCE_RAW: alpha"));
    assert!(v["lines"][6]
        .as_str()
        .unwrap()
        .contains("EPISTEMIC_FLAG: PROBABLE"));
    assert!(v["lines"][7]
        .as_str()
        .unwrap()
        .contains("EPISTEMIC_FLAG: POSSIBLE"));
}
#[test]
fn defect_seismic_malformed_rows_rejected() {
    assert!(handle_op("seismic", &json!({"root":"r","rows":[{"parent_uuid":"r"}]})).is_err());
    assert!(handle_op(
        "seismic",
        &json!({"root":"r","rows":[{"item_uuid":"a","parent_uuid":42}]})
    )
    .is_err());
    assert!(handle_op("seismic", &json!({"root":"r","rows":["nope"]})).is_err());
}
#[test]
fn defect_triage_triad_malformed_rejected() {
    assert!(handle_op("triage", &json!({"events":[{"epistemic_flag":"BULLSHIT"}]})).is_err());
    assert!(handle_op("triage", &json!({"events":["nope"]})).is_err());
    assert!(handle_op(
        "triad",
        &json!({"compiled_at":"t","claims":[{"trust_weight":2.0}]})
    )
    .is_err());
    assert!(handle_op("triad", &json!({"compiled_at":"t","claims":["nope"]})).is_err());
}
