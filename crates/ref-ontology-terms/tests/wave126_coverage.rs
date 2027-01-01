use ref_ontology_terms::{InMemoryOntology, OntologyStore, OntologyTerm, TermType, TernaryValence};

#[test]
fn valid_bootstrap_and_load_preserved_wave126() {
    let o = InMemoryOntology::bootstrap_core();
    assert_eq!(o.all_terms().len(), 50);
    assert_eq!(o.resolve("RECEIPT").unwrap().term_type, TermType::Object);
    assert!(o.is_a("RECEIPT", "OBJECT"));
    assert!(!o.is_a("OBJECT", "RECEIPT"));
    assert!(o.children("NOPE").is_empty());
    let loaded = InMemoryOntology::load_from_json(
        br#"[{"term":"ROOT","definition":"r","parents":[],"term_type":"Object","default_valence":0}]"#,
    )
    .unwrap();
    assert_eq!(loaded.all_terms().len(), 1);
    assert!(InMemoryOntology::load_from_json(b"[]").is_ok());
}

#[test]
fn organelle_invisible_terms_and_field_classes_distinct() {
    use organelle_host::{CallContext, Host};
    use serde_json::json;
    let h = Host::new();
    let o = ref_ontology_terms::organelle();
    let call = |op: &str, input| o.handle(&CallContext::new("t", vec![]), &*h, op, input);
    // Invisible-suffixed identities resolved to null instead of
    // being rejected as non-canonical.
    for term in [
        "RECEIPT\u{fe0f}",
        "RECEIPT\u{e0041}",
        "RECEIPT\u{3164}",
        "RECEIPT\u{206a}",
    ] {
        assert!(
            call("resolve", json!({"term": term})).is_err(),
            "{term:?} accepted"
        );
    }
    let missing = call("resolve", json!({})).unwrap_err();
    let mistyped = call("resolve", json!({"term": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    let empty = call("resolve", json!({"term": ""})).unwrap_err();
    let oversize = call("resolve", json!({"term": "x".repeat(257)})).unwrap_err();
    assert!(empty.message.contains("empty"), "{}", empty.message);
    assert!(oversize.message.contains("256"), "{}", oversize.message);
    // Unknown well-formed term stays null; count exact.
    assert_eq!(
        call("resolve", json!({"term": "NOPE"})).unwrap(),
        json!(null)
    );
    assert_eq!(call("count", json!({})).unwrap(), json!({"terms": 50}));
}

#[test]
fn term_direct_deserialize_enforces_canonical_domain() {
    // Direct Deserialize enforced only valence + unknown fields:
    // padded/blank/oversize identities and duplicate parents loaded.
    let bad = [
        serde_json::json!({"term": " A", "definition": "d", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "", "definition": "d", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "A\u{fe0f}", "definition": "d", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "x".repeat(257), "definition": "d", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "A", "definition": "  ", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "A", "definition": " d ", "parents": [], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "A", "definition": "d", "parents": ["R", "R"], "term_type": "Object", "default_valence": 0}),
        serde_json::json!({"term": "A", "definition": "d", "parents": [" R"], "term_type": "Object", "default_valence": 0}),
    ];
    for (i, v) in bad.into_iter().enumerate() {
        assert!(
            serde_json::from_value::<OntologyTerm>(v).is_err(),
            "case {i} accepted"
        );
    }
    let ok: OntologyTerm = serde_json::from_value(serde_json::json!({
        "term": "A", "definition": "d", "parents": ["R"],
        "term_type": "Object", "default_valence": -1
    }))
    .unwrap();
    assert_eq!(ok.default_valence, -1);
}

#[test]
fn load_rejects_case_duplicate_and_invisible_terms() {
    // "A" and "a" loaded as distinct lookalike identities;
    // extended invisibles passed the format-char set.
    let bad: &[&[u8]] = &[
        br#"[{"term":"A","definition":"1","parents":[],"term_type":"Object","default_valence":0},
             {"term":"a","definition":"2","parents":[],"term_type":"Object","default_valence":0}]"#,
        "[{\"term\":\"A\\ufe0f\",\"definition\":\"1\",\"parents\":[],\"term_type\":\"Object\",\"default_valence\":0}]"
            .as_bytes(),
        "[{\"term\":\"A\",\"definition\":\"bad\\u202edef\",\"parents\":[],\"term_type\":\"Object\",\"default_valence\":0}]"
            .as_bytes(),
        br#"[{"term":"A","definition":" padded ","parents":[],"term_type":"Object","default_valence":0}]"#,
    ];
    for (i, input) in bad.iter().enumerate() {
        assert!(
            InMemoryOntology::load_from_json(input).is_err(),
            "case {i} accepted"
        );
    }
}

#[test]
fn manifest_schema_describes_canonical_rule() {
    use serde_json::json;
    let o = ref_ontology_terms::organelle();
    let m = serde_json::to_value(o.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{}", c["op"]);
        assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
        for (field, schema) in c["input_schema"]["properties"].as_object().unwrap() {
            let desc = schema["description"].as_str().unwrap_or("");
            assert!(
                desc.contains("canonical"),
                "{}.{} schema lacks canonical rule: {schema}",
                c["op"],
                field
            );
            assert_eq!(schema["maxLength"], json!(256));
        }
    }
}

#[test]
fn valence_and_term_type_wire_guard() {
    // Guard: pinned wire forms. from_int out-of-range -> Candidate
    // is pinned by the crate's own unit test; do not change it here.
    assert_eq!(TernaryValence::from_int(99), TernaryValence::Candidate);
    assert_eq!(
        serde_json::to_value(TernaryValence::Proven).unwrap(),
        serde_json::json!("Proven")
    );
    assert!(
        serde_json::from_value::<TernaryValence>(serde_json::json!("proven")).is_err(),
        "lowercase valence accepted"
    );
    assert!(serde_json::from_value::<TernaryValence>(serde_json::json!(1)).is_err());
    assert_eq!(
        serde_json::to_value(TermType::Agent).unwrap(),
        serde_json::json!("Agent")
    );
    assert!(serde_json::from_value::<TermType>(serde_json::json!("agent")).is_err());
    let o = InMemoryOntology::bootstrap_core();
    let agents: Vec<&str> = o
        .by_type(TermType::Agent)
        .iter()
        .map(|t| t.term.as_str())
        .collect();
    let mut sorted = agents.clone();
    sorted.sort_unstable();
    assert_eq!(agents, sorted);
}
