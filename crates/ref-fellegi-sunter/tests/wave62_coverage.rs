//! Wave62 coverage: unknown fields, canonical identities, char bounds (HOLD Jan1).
use ref_fellegi_sunter::{classify, handle_op, manifest, score};
use serde_json::json;

fn fields() -> serde_json::Value {
    json!([{"name":"surname","m":0.9,"u":0.01,"agree":true},
           {"name":"date of birth","m":0.95,"u":0.001,"agree":true}])
}

#[test]
fn valid_semantics_preserved() {
    // m == u carries no information: weight 0, posterior == prior.
    let o = score(&json!({"prior_match_prob":0.25,"fields":[
        {"name":"x","m":0.5,"u":0.5,"agree":true}]}))
    .unwrap();
    assert_eq!(o["total_weight"], 0.0);
    assert_eq!(o["posterior_match_prob"], 0.25);
    // Internal spaces in field names are legitimate identities.
    let o = score(&json!({"prior_match_prob":0.001,"fields":fields()})).unwrap();
    assert!((o["likelihood_ratio"].as_f64().unwrap() - 85500.0).abs() < 1e-6);
    let o = classify(&json!({"upper":10.0,"lower":0.0,"pairs":[
        {"id":"pair 1","fields":fields()}]}))
    .unwrap();
    assert_eq!(o["counts"]["match"], 1);
}

#[test]
fn unknown_top_level_fields_rejected() {
    // A typo'd extra field was silently ignored; schemas were open.
    assert!(score(&json!({"prior_match_prob":0.5,"fields":fields(),"threshold":10.0})).is_err());
    assert!(classify(
        &json!({"upper":10.0,"lower":0.0,"prior_match_prob":0.5,"pairs":[
        {"id":"a","fields":fields()}]})
    )
    .is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
    }
}

#[test]
fn unknown_nested_fields_rejected() {
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"x","m":0.9,"u":0.1,"agree":true,"weight_hint":3.0}]}))
    .is_err());
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":[
        {"id":"a","label":"match","fields":fields()}]}))
    .is_err());
}

#[test]
fn canonical_field_names() {
    // Padded/blank/control names were distinct identities, so the
    // duplicate-name guard could be bypassed to double-count a field.
    for name in [" surname", "surname ", "   ", "sur\tname", "sur\nname"] {
        assert!(
            score(&json!({"prior_match_prob":0.5,"fields":[
                {"name":name,"m":0.9,"u":0.1,"agree":true}]}))
            .is_err(),
            "{name:?}"
        );
    }
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"surname","m":0.9,"u":0.1,"agree":true},
        {"name":" surname","m":0.9,"u":0.1,"agree":true}]}))
    .is_err());
}

#[test]
fn pair_ids_unique_canonical() {
    // Duplicate pair ids made classification rows indistinguishable.
    let f = fields();
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":[
        {"id":"a","fields":f},{"id":"a","fields":f}]}))
    .is_err());
    for id in [" a", "a ", "   ", "a\tb"] {
        assert!(
            classify(&json!({"upper":10.0,"lower":0.0,"pairs":[{"id":id,"fields":f}]})).is_err(),
            "{id:?}"
        );
    }
    let _ = handle_op("score", &json!({"prior_match_prob":0.5,"fields":f})).unwrap();
}

#[test]
fn name_id_bound_counts_chars() {
    // Bound promised 1..=256 chars but counted bytes: a 200-char name
    // of 4-byte scalars (800 bytes) was refused.
    let name = "\u{1f980}".repeat(200);
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":name,"m":0.9,"u":0.1,"agree":true}]}))
    .is_ok());
    let id = "\u{1f980}".repeat(200);
    assert!(classify(&json!({"upper":10.0,"lower":0.0,"pairs":[
        {"id":id,"fields":fields()}]}))
    .is_ok());
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[
        {"name":"x".repeat(257),"m":0.9,"u":0.1,"agree":true}]}))
    .is_err());
}
