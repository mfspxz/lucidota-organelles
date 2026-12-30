//! Wave69: closed schemas, id bounds, catalog fields, output budget.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_groq_catalog::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let p = handle_op("price_table", &json!({})).unwrap();
    assert_eq!(p["price"].as_array().unwrap().len(), 9);
    let r = handle_op(
        "rank",
        &json!({"models":[{"id":"llama-3.3-70b-versatile"},{"id":"llama-3.1-8b-instant"}]}),
    )
    .unwrap();
    assert_eq!(r["default_model"], json!("llama-3.1-8b-instant"));
    assert_eq!(r["unknown_pricing_models"], json!([]));
}
#[test]
fn schema_closed_fields_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    assert_eq!(
        manifest().contracts[0].input_schema["properties"]["models"]["maxItems"],
        100000
    );
}
#[test]
fn model_id_identity_bounded() {
    for id in ["x".repeat(4097), "llama 3".to_string(), "a\tb".to_string()] {
        assert!(
            handle_op("rank", &json!({"models":[{"id":id}]})).is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn catalog_fields_validated_when_present() {
    // Real entries carry object/created/owned_by; mistyped ones must not
    // be silently ignored beside a valid id.
    for bad in [
        json!({"models":[{"id":"x-unknown","object":"banana"}]}),
        json!({"models":[{"id":"x-unknown","object":7}]}),
        json!({"models":[{"id":"x-unknown","created":"yesterday"}]}),
        json!({"models":[{"id":"x-unknown","created":-1}]}),
        json!({"models":[{"id":"x-unknown","owned_by":7}]}),
        json!({"models":[{"id":"x-unknown","owned_by":" padded"}]}),
    ] {
        assert!(handle_op("rank", &bad).is_err(), "{bad}");
    }
}
#[test]
fn unknown_id_output_budgeted() {
    // 1000 unknown ids of 2000 chars each: 2M chars echoed in the output.
    let models: Vec<_> = (0..1000)
        .map(|i| json!({"id": format!("u{i}-{}", "x".repeat(2000))}))
        .collect();
    assert!(handle_op("rank", &json!({"models":models})).is_err());
}
#[test]
fn guard_padded_ids_and_catalog_extras() {
    // Padded ids normalize by trimming (pinned); well-typed catalog
    // extras and empty input keep working.
    let r = handle_op(
        "rank",
        &json!({"models":[{"id":" llama-3.1-8b-instant ","object":"model","created":1,"owned_by":"x"}]}),
    )
    .unwrap();
    assert_eq!(r["default_model"], json!("llama-3.1-8b-instant"));
    let r = handle_op("rank", &json!({"models":[]})).unwrap();
    assert_eq!(r["default_model"], json!(null));
    assert_eq!(r["ranked_known"], json!([]));
}
