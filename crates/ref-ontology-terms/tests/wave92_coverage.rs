use ref_ontology_terms::{InMemoryOntology, OntologyStore};

#[test]
fn valid_bootstrap_and_load_preserved() {
    let o = InMemoryOntology::bootstrap_core();
    assert_eq!(o.all_terms().len(), 50);
    assert!(o.is_a("RECEIPT", "OBJECT"));
    assert!(o.resolve("RECEIPT").is_some());
    let loaded = InMemoryOntology::load_from_json(
        br#"[{"term":"ROOT","definition":"r","parents":[],"term_type":"Object","default_valence":0},
             {"term":"CHILD","definition":"c","parents":["ROOT"],"term_type":"Object","default_valence":1}]"#,
    )
    .unwrap();
    assert!(loaded.is_a("CHILD", "ROOT"));
    assert_eq!(loaded.children("ROOT").len(), 1);
}

#[test]
fn organelle_input_strict_and_schema_closed() {
    use organelle_host::{CallContext, Host};
    use serde_json::json;
    let h = Host::new();
    let o = ref_ontology_terms::organelle();
    let call = |op: &str, input| o.handle(&CallContext::new("t", vec![]), &*h, op, input);
    // Mistyped/missing fields silently became "" -> null / false.
    for (op, input) in [
        ("resolve", json!({})),
        ("resolve", json!({"term": 42})),
        ("resolve", json!({"term": "RECEIPT", "extra": 1})),
        ("resolve", json!(["RECEIPT"])),
        ("is_a", json!({"child": "RECEIPT"})),
        ("is_a", json!({"child": "RECEIPT", "parent": null})),
        ("count", json!({"verbose": true})),
    ] {
        assert!(call(op, input.clone()).is_err(), "{op} {input}");
    }
    let long = format!("{}\u{202e}", "x".repeat(5000));
    let e = call(&long, json!({})).unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
    // Valid calls still work; unknown term stays null.
    assert_eq!(
        call("resolve", json!({"term": "NOPE"})).unwrap(),
        json!(null)
    );
    assert_eq!(call("count", json!({})).unwrap(), json!({"terms": 50}));
    // Schemas were open (no additionalProperties:false) and the
    // manifest declared Proven for a legacy non-lock term set.
    let m = serde_json::to_value(o.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert_eq!(c["mutation_class"], json!("read_only"), "{}", c["op"]);
    }
    assert_ne!(m["authority"]["declared_valence"], json!("proven"));
}

#[test]
fn load_from_json_validates_terms() {
    let bad: &[&[u8]] = &[
        // Duplicate term silently overwrote the first definition.
        br#"[{"term":"A","definition":"1","parents":[],"term_type":"Object","default_valence":0},
             {"term":"A","definition":"2","parents":[],"term_type":"Object","default_valence":0}]"#,
        // Valence outside -1/0/+1.
        br#"[{"term":"A","definition":"1","parents":[],"term_type":"Object","default_valence":99}]"#,
        // Ghost parent.
        br#"[{"term":"A","definition":"1","parents":["GHOST"],"term_type":"Object","default_valence":0}]"#,
        // Self parent / cycle.
        br#"[{"term":"A","definition":"1","parents":["A"],"term_type":"Object","default_valence":0}]"#,
        br#"[{"term":"A","definition":"1","parents":["B"],"term_type":"Object","default_valence":0},
             {"term":"B","definition":"2","parents":["A"],"term_type":"Object","default_valence":0}]"#,
        // Duplicate parents.
        br#"[{"term":"R","definition":"r","parents":[],"term_type":"Object","default_valence":0},
             {"term":"A","definition":"1","parents":["R","R"],"term_type":"Object","default_valence":0}]"#,
        // Unknown field silently ignored.
        br#"[{"term":"A","definition":"1","parents":[],"term_type":"Object","default_valence":0,"valence":1}]"#,
        // Padded / blank / control identities and definitions.
        br#"[{"term":" A","definition":"1","parents":[],"term_type":"Object","default_valence":0}]"#,
        br#"[{"term":"","definition":"1","parents":[],"term_type":"Object","default_valence":0}]"#,
        br#"[{"term":"A","definition":"  ","parents":[],"term_type":"Object","default_valence":0}]"#,
    ];
    for (i, input) in bad.iter().enumerate() {
        assert!(InMemoryOntology::load_from_json(input).is_err(), "case {i}");
    }
}

#[test]
fn is_a_ghost_and_deterministic_order() {
    let o = InMemoryOntology::bootstrap_core();
    // Reflexivity fired before existence: ghost is-a itself.
    assert!(!o.is_a("NOPE", "NOPE"));
    assert!(o.is_a("RECEIPT", "RECEIPT"));
    // HashMap iteration order leaked into every listing.
    let names: Vec<&str> = o.all_terms().iter().map(|t| t.term.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    let kids: Vec<&str> = o
        .children("OBJECT")
        .iter()
        .map(|t| t.term.as_str())
        .collect();
    let mut ks = kids.clone();
    ks.sort_unstable();
    assert_eq!(kids, ks);
}

#[test]
fn term_deserialize_enforces_domain() {
    use ref_ontology_terms::OntologyTerm;
    // Derived Deserialize bypassed the valence domain and unknown fields.
    let v: Result<OntologyTerm, _> = serde_json::from_value(serde_json::json!({
        "term": "A", "definition": "d", "parents": [],
        "term_type": "Object", "default_valence": 99
    }));
    assert!(v.is_err());
    let v: Result<OntologyTerm, _> = serde_json::from_value(serde_json::json!({
        "term": "A", "definition": "d", "parents": [],
        "term_type": "Object", "default_valence": 0, "extra": 1
    }));
    assert!(v.is_err());
}

#[test]
fn load_caps_and_deep_chain() {
    // Term count was unbounded.
    let mut many = String::from("[");
    for i in 0..10_001 {
        if i > 0 {
            many.push(',');
        }
        many.push_str(&format!(
            r#"{{"term":"T{i}","definition":"d","parents":[],"term_type":"Object","default_valence":0}}"#
        ));
    }
    many.push(']');
    assert!(InMemoryOntology::load_from_json(many.as_bytes()).is_err());
    // A deep legitimate chain still resolves.
    let mut chain = String::from("[");
    for i in 0..2000 {
        if i > 0 {
            chain.push(',');
        }
        let parent = if i == 0 {
            "[]".to_string()
        } else {
            format!(r#"["T{}"]"#, i - 1)
        };
        chain.push_str(&format!(
            r#"{{"term":"T{i}","definition":"d","parents":{parent},"term_type":"Object","default_valence":0}}"#
        ));
    }
    chain.push(']');
    let o = InMemoryOntology::load_from_json(chain.as_bytes()).unwrap();
    assert!(o.is_a("T1999", "T0"));
    assert!(!o.is_a("T0", "T1999"));
}
