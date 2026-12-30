use ref_beta_record_linkage::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "posterior",
        &json!({"alpha":1,"beta":9,"matches":0,"nonmatches":0}),
    )
    .unwrap();
    assert_eq!(o["level"], json!(0.95));
    assert_eq!(o["posterior_mode"], json!(null));
    assert!((o["posterior_mean"].as_f64().unwrap() - 0.1).abs() < 1e-12);
    let o = handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}]}),
    )
    .unwrap();
    assert_eq!(o["beta_binomial"], json!(null));
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":1,"nonmatches":1,"levell":0.5})
    )
    .is_err());
    assert!(handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":1,"nonmatches":1,"fields":[]})
    )
    .is_err());
    assert!(handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true,"weigth":2}]})
    )
    .is_err());
    assert!(handle_op("evidence",&json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":true}],"trial":5,"batch_matches":1})).is_err());
    assert!(handle_op("posterior", &json!([])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn field_identity_rejected() {
    for name in ["", " ", " x", "x "] {
        assert!(
            handle_op(
                "evidence",
                &json!({"alpha":1,"beta":1,"fields":[{"name":name,"m":0.9,"u":0.1,"agree":true}]})
            )
            .is_err(),
            "{name:?}"
        );
    }
    // duplicate field name would double-count the same evidence
    assert!(handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[
        {"name":"x","m":0.9,"u":0.1,"agree":true},{"name":"x","m":0.9,"u":0.1,"agree":true}]})
    )
    .is_err());
}
#[test]
fn unbounded_fields_capped() {
    let fields: Vec<_> = (0..100_001)
        .map(|i| json!({"name":format!("f{i}"),"m":0.9,"u":0.1,"agree":true}))
        .collect();
    assert!(handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":fields})).is_err());
}
#[test]
fn numeric_overflow_not_null() {
    // a+b overflows: mean/variance NaN used to serialize as null
    assert!(handle_op(
        "posterior",
        &json!({"alpha":1e308,"beta":1e308,"matches":0,"nonmatches":0})
    )
    .is_err());
    assert!(handle_op(
        "posterior",
        &json!({"alpha":1e308,"beta":1,"matches":0,"nonmatches":0})
    )
    .is_err());
    // likelihood ratio overflow: posterior prob NaN used to serialize as null
    assert!(handle_op("evidence",&json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.999999999999,"u":5e-324,"agree":true}]})).is_err());
}
#[test]
fn mistyped_fields_rejected() {
    assert!(handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":1,"nonmatches":1,"level":null})
    )
    .is_err());
    assert!(handle_op(
        "posterior",
        &json!({"alpha":"1","beta":1,"matches":1,"nonmatches":1})
    )
    .is_err());
    assert!(handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":["x"]})).is_err());
    assert!(handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"x","m":0.9,"u":0.1,"agree":"yes"}]})
    )
    .is_err());
}
