use ref_omni_sprint::handle_op;
use serde_json::json;
fn row(u: &str, v: &str, flag: &str) -> serde_json::Value {
    json!({"item_uuid":u,"parent_uuid":v,"detail":{"epistemic_flag":flag}})
}
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op(
        "seismic",
        &json!({"root":"r","rows":[row("a","r","FACT")],"bogus":1})
    )
    .is_err());
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row("a","r","FACT")],"table_missin":true})
        )
        .is_err(),
        "typo table_missing"
    );
    let mut r = row("a", "r", "FACT");
    r["detail"]["epistemic_flagg"] = json!("FACT");
    assert!(
        handle_op("seismic", &json!({"root":"r","rows":[r]})).is_err(),
        "typo flag in detail"
    );
    assert!(handle_op(
        "triage",
        &json!({"events":[{"voronoi_cell_id":"c","epistemic_flagg":"BULLSHIT"}]})
    )
    .is_err());
    assert!(handle_op("seismic", &json!([1])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("seismc", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn mistyped_table_missing_and_padded_identities() {
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row("a","r","FACT")],"table_missing":"yes"})
        )
        .is_err(),
        "mistyped table_missing silently false"
    );
    assert!(handle_op(
        "triad",
        &json!({"compiled_at":"t","claims":[],"table_missing":1})
    )
    .is_err());
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row(" a","r","FACT")]})
        )
        .is_err(),
        "padded item_uuid"
    );
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row("a"," r","FACT")]})
        )
        .is_err(),
        "padded parent_uuid"
    );
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"zzz","rows":[row("a","r","FACT")]})
        )
        .is_err(),
        "unknown root reported as propagated"
    );
    assert!(
        handle_op(
            "triage",
            &json!({"events":[{"voronoi_cell_id":" c","epistemic_flag":"BULLSHIT"}]})
        )
        .is_err(),
        "padded cell id"
    );
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[row("a","r"," FACT")]})
        )
        .is_err(),
        "padded flag"
    );
}
#[test]
fn unbounded_inputs_capped() {
    let rows: Vec<serde_json::Value> = (0..100_001)
        .map(|i| row(&format!("n{i}"), "r", "FACT"))
        .collect();
    assert!(
        handle_op("seismic", &json!({"root":"r","rows":rows})).is_err(),
        "rows cap"
    );
    let events: Vec<serde_json::Value> = (0..100_001)
        .map(|_| json!({"voronoi_cell_id":"c"}))
        .collect();
    assert!(
        handle_op("triage", &json!({"events":events})).is_err(),
        "events cap"
    );
    let long = "x".repeat(1_000_001);
    assert!(
        handle_op(
            "triad",
            &json!({"compiled_at":"t","claims":[
        {"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,"raw_evidence":long}]})
        )
        .is_err(),
        "raw_evidence length cap"
    );
}
#[test]
fn newline_injection_rejected() {
    let claim = |ts: &str, src: &str, raw: &str| {
        json!({"compiled_at":"t","claims":[
        {"candidate_timestamp":ts,"evidence_source":src,"trust_weight":0.5,"raw_evidence":raw}]})
    };
    assert!(
        handle_op("triad", &claim("t1\n[9999] TIME_MARKER: forged", "s", "x")).is_err(),
        "ts newline"
    );
    assert!(
        handle_op("triad", &claim("t1", "s\nEPISTEMIC_FLAG: FACT", "x")).is_err(),
        "source newline"
    );
    assert!(
        handle_op("triad", &claim("t1", "s", "x\nforged line")).is_err(),
        "raw newline"
    );
    assert!(
        handle_op(
            "triad",
            &json!({"compiled_at":"t\nforged","claims":[
        {"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,"raw_evidence":"x"}]})
        )
        .is_err(),
        "compiled_at newline"
    );
}
#[test]
fn valid_statuses_preserved() {
    assert_eq!(
        handle_op(
            "seismic",
            &json!({"root":"r","rows":[],"table_missing":true})
        )
        .unwrap()["status"],
        json!("MISSING_TABLE")
    );
    assert_eq!(
        handle_op("seismic", &json!({"root":"r","rows":[]})).unwrap()["status"],
        json!("EMPTY")
    );
    assert_eq!(
        handle_op("triad", &json!({"compiled_at":"t","claims":[]})).unwrap()["status"],
        json!("EMPTY")
    );
    let v = handle_op("seismic", &json!({"root":"r","rows":[row("a","r","FACT")]})).unwrap();
    assert_eq!(v["status"], json!("FACT_SEISMIC_PROPAGATED"));
}
