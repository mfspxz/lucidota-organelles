use organelle_host::{CallContext, Host, Organelle};
use ref_ontology_terms::{InMemoryOntology, OntologyStore};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = ref_ontology_terms::organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_bootstrap_resolve_count_preserved_wave162() {
    let o = InMemoryOntology::bootstrap_core();
    assert_eq!(o.all_terms().len(), 50);
    assert!(o.is_a("RECEIPT", "OBJECT"));
    assert_eq!(call("count", json!({})).unwrap(), json!({"terms": 50}));
    assert_eq!(
        call("resolve", json!({"term": "NOPE"})).unwrap(),
        json!(null)
    );
}

#[test]
fn extended_invisibles_rejected_everywhere() {
    // U+E0100 minted lookalike term identities and hid in prose.
    assert!(call("resolve", json!({"term": "RECEIPT\u{e0100}"})).is_err());
    assert!(call(
        "is_a",
        json!({"child": "RECEIPT", "parent": "OBJECT\u{e0100}"})
    )
    .is_err());
    let bad_term = "[{\"term\":\"ROOT\\u{e0100}\",\"definition\":\"r\",\"parents\":[],\"term_type\":\"Object\",\"default_valence\":0}]";
    assert!(InMemoryOntology::load_from_json(bad_term.as_bytes()).is_err());
    let bad_def = "[{\"term\":\"ROOT\",\"definition\":\"r\\u{e0100}\",\"parents\":[],\"term_type\":\"Object\",\"default_valence\":0}]";
    assert!(
        InMemoryOntology::load_from_json(bad_def.as_bytes()).is_err(),
        "invisible definition loaded"
    );
    let e = call("nope\u{e0100}", json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "op echo unmasked: {}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_shape_named() {
    let missing = call("resolve", json!({})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    for (input, shape) in [
        (json!({"term": null}), "null"),
        (json!({"term": 42}), "number"),
        (json!({"term": []}), "array"),
        (json!({"child": "RECEIPT", "parent": true}), "boolean"),
    ] {
        let op = if input.get("child").is_some() {
            "is_a"
        } else {
            "resolve"
        };
        let e = call(op, input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape {shape} not named: {}",
            e.message
        );
    }
}

#[test]
fn non_object_and_unknown_field_shape_named() {
    for (input, shape) in [
        (json!([]), "array"),
        (json!("x"), "string"),
        (json!(42), "number"),
    ] {
        let e = call("resolve", input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape not named: {}",
            e.message
        );
    }
    let e = call("resolve", json!({"term": "RECEIPT", "extra\u{e0100}": 42})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    assert!(
        !e.message.contains('\u{e0100}'),
        "echo unmasked: {}",
        e.message
    );
}

#[test]
fn parents_case_insensitive_duplicates_rejected() {
    // Direct Deserialize unique-checked parents exactly, so
    // ["Root","ROOT"] loaded as two parents of one identity.
    let dup = r#"{"term":"CHILD","definition":"c","parents":["Root","ROOT"],"term_type":"Object","default_valence":0}"#;
    let v: Result<ref_ontology_terms::OntologyTerm, _> = serde_json::from_str(dup);
    assert!(v.is_err(), "case-duplicate parents deserialized");
    let ok = r#"{"term":"CHILD","definition":"c","parents":["ROOT","TOOL"],"term_type":"Object","default_valence":0}"#;
    assert!(serde_json::from_str::<ref_ontology_terms::OntologyTerm>(ok).is_ok());
}

#[test]
fn duplicate_json_keys_and_manifest_strict() {
    // Duplicate keys silently last-won in term records.
    let dup = "[{\"term\":\"ROOT\",\"term\":\"EVIL\",\"definition\":\"r\",\"parents\":[],\"term_type\":\"Object\",\"default_valence\":0}]";
    assert!(
        InMemoryOntology::load_from_json(dup.as_bytes()).is_err(),
        "duplicate term key loaded"
    );
    let h = Host::new();
    let o: Arc<dyn Organelle> = ref_ontology_terms::organelle();
    let _ = &*h;
    let m = serde_json::to_value(o.manifest()).unwrap();
    let desc = m["description"].as_str().unwrap_or("");
    assert!(
        desc.contains("strict invisible/missing-null-mistyped"),
        "manifest lacks strict declaration: {desc}"
    );
    for c in m["contracts"].as_array().unwrap() {
        let d = c["description"].as_str().unwrap_or("");
        assert!(
            d.contains("strict invisible/missing-null-mistyped"),
            "{} contract lacks strict declaration: {d}",
            c["op"]
        );
    }
}
