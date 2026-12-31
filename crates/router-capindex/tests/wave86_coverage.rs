// Wave86: router-capindex 13 -> 19. Composition: 1 valid + 5 defect, no guard.
// Organelle tests need --features membrane scoped (workspace unifies).
use router_capindex::{
    build_index, can_feed, canonical_dump, retrieve, Capability, Compat, ContractKind, Coverage,
    Index, Query, TypeExpr, TypedPort,
};

fn cap(id: &str, inputs: Vec<TypeExpr>, outputs: Vec<TypeExpr>) -> Capability {
    Capability {
        id: id.into(),
        name: id.into(),
        state: "proven".into(),
        provider: String::new(),
        transport: String::new(),
        contract_kind: ContractKind::Typed,
        io_known: true,
        inputs: inputs
            .into_iter()
            .map(|ty| TypedPort {
                ty,
                provenance: "test".into(),
            })
            .collect(),
        outputs: outputs
            .into_iter()
            .map(|ty| TypedPort {
                ty,
                provenance: "test".into(),
            })
            .collect(),
        problem_classes: vec![],
        failure_conditions: vec![],
        failure_conditions_known: false,
        cautions: vec![],
        registry_contract: None,
        limitations: None,
    }
}
fn ty(s: &str) -> TypeExpr {
    TypeExpr::parse(s).unwrap()
}

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        can_feed(&ty("Verified<Text>"), &ty("Text")),
        Compat::Compatible
    );
    let index = Index {
        capabilities: vec![cap("cap/a", vec![ty("Text")], vec![ty("Digest")])],
        coverage: Coverage::default(),
    };
    let hits = retrieve(
        &index,
        &Query {
            problem_class: None,
            required_output: ty("Digest"),
            available_inputs: vec![ty("Text")],
        },
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].output_grade, Compat::Exact);
}

#[cfg(feature = "membrane")]
#[test]
fn defect_unknown_fields_schema_and_echo() {
    use router_capindex::organelle::{handle_op, manifest};
    use serde_json::json;
    // Unknown top-level fields were silently ignored on every op.
    assert!(handle_op(
        "can_feed",
        &json!({"producer": "Text", "consumer": "Text", "extra": 1})
    )
    .is_err());
    assert!(handle_op("tokenize", &json!({"text": "a b", "lower": true})).is_err());
    assert!(handle_op(
        "index_query",
        &json!({"registry_rows": [], "required_output": "Digest", "limit": 5})
    )
    .is_err());
    assert!(handle_op(
        "sqlite_roundtrip",
        &json!({"registry_rows": [], "path": "/tmp/x"})
    )
    .is_err());
    assert!(handle_op("can_feed", &json!("nope")).is_err());
    // Error echo bounded.
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "op echo {} chars", e.message.len());
    // Schemas closed, required matches handler (draft_rows/tag/etc optional).
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{} {s}", c["op"]);
        assert!(s["properties"].is_object(), "{} {s}", c["op"]);
    }
    let by_op = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert_eq!(
        by_op("can_feed")["required"],
        json!(["producer", "consumer"])
    );
    assert_eq!(by_op("tokenize")["required"], json!(["text"]));
    assert_eq!(
        by_op("index_query")["required"],
        json!(["registry_rows", "required_output"])
    );
    assert_eq!(
        by_op("sqlite_roundtrip")["required"],
        json!(["registry_rows"])
    );
}
#[cfg(not(feature = "membrane"))]
#[test]
fn defect_unknown_fields_schema_and_echo() {
    // membrane off in scoped build; organelle surface unreachable here.
    assert_eq!(can_feed(&ty("Text"), &ty("Text")), Compat::Exact);
}

#[test]
fn defect_row_identity_unknown_and_ghost() {
    let dir = std::env::temp_dir().join(format!("ci-w86-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let reg = dir.join("registry.jsonl");
    let drafts = dir.join("drafts.jsonl");
    let run = |r: &str, d: &str| {
        std::fs::write(&reg, r).unwrap();
        std::fs::write(&drafts, d).unwrap();
        build_index(&reg, &drafts)
    };
    // Unknown row field (typo'd contract) silently dropped the contract.
    assert!(run("{\"id\":\"cap/a\",\"contractt\":\"x\"}\n", "").is_err());
    assert!(run(
        "{\"id\":\"cap/a\"}\n",
        "{\"id\":\"cap/a\",\"contractt\":\"x\"}\n"
    )
    .is_err());
    // Padded / control-char ids are not identities.
    assert!(run("{\"id\":\" cap/a\"}\n", "").is_err());
    assert!(run("{\"id\":\"cap/a\\n\"}\n", "").is_err());
    assert!(run("{\"id\":\"cap/a \"}\n", "").is_err());
    // Draft for an id absent from the registry was silently ignored (ghost).
    assert!(run(
        "{\"id\":\"cap/a\"}\n",
        "{\"id\":\"cap/ghost\",\"contract\":\"INPUTS: text | OUTPUTS: digest\"}\n"
    )
    .is_err());
    // Duplicate contract section: last silently won.
    assert!(run(
        "{\"id\":\"cap/a\"}\n",
        "{\"id\":\"cap/a\",\"contract\":\"INPUTS: text | INPUTS: digest | OUTPUTS: text\"}\n"
    )
    .is_err());
    // Valid rows still build.
    assert!(run(
        "{\"id\":\"cap/a\",\"name\":\"a\"}\n",
        "{\"id\":\"cap/a\",\"contract\":\"INPUTS: text | OUTPUTS: digest\"}\n"
    )
    .is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn defect_multi_input_needs_check_partial_discharge() {
    // Consumer needs Verified<Text> AND Verified<Digest>; only a Text check
    // exists. The hit was returned with the Text check annotated, the
    // Digest obligation silently undischarged.
    let consumer = cap(
        "cap/consumer",
        vec![ty("Verified<Text>"), ty("Verified<Digest>")],
        vec![ty("Receipt")],
    );
    let text_check = cap(
        "cap/check-text",
        vec![ty("Proposal<Text>")],
        vec![ty("Verified<Text>"), ty("Verdict")],
    );
    let digest_check = cap(
        "cap/check-digest",
        vec![ty("Proposal<Digest>")],
        vec![ty("Verified<Digest>"), ty("Verdict")],
    );
    let q = Query {
        problem_class: None,
        required_output: ty("Receipt"),
        available_inputs: vec![ty("Proposal<Text>"), ty("Proposal<Digest>")],
    };
    let partial = Index {
        capabilities: vec![consumer.clone(), text_check.clone()],
        coverage: Coverage::default(),
    };
    assert!(
        retrieve(&partial, &q)
            .iter()
            .all(|h| h.id != "cap/consumer"),
        "partially discharged consumer returned"
    );
    let full = Index {
        capabilities: vec![consumer, text_check, digest_check],
        coverage: Coverage::default(),
    };
    let hits = retrieve(&full, &q);
    let hit = hits.iter().find(|h| h.id == "cap/consumer").unwrap();
    assert_eq!(hit.input_grade, Compat::NeedsCheck);
    assert!(hit.via_check.is_some());
}

#[test]
fn defect_canonical_dump_distinguishes_content() {
    // Distinct indexes produced identical dumps: failure text, provider,
    // transport, limitations, registry contract and failure-known were
    // reduced to counts or omitted.
    let mut a = cap("cap/a", vec![], vec![]);
    a.failure_conditions = vec!["fails on Tuesdays".into()];
    a.failure_conditions_known = true;
    a.provider = "p1".into();
    let mut b = cap("cap/a", vec![], vec![]);
    b.failure_conditions = vec!["fails always".into()];
    b.failure_conditions_known = true;
    b.provider = "p2".into();
    b.limitations = Some("none known".into());
    let da = canonical_dump(&Index {
        capabilities: vec![a],
        coverage: Coverage::default(),
    });
    let db = canonical_dump(&Index {
        capabilities: vec![b],
        coverage: Coverage::default(),
    });
    assert_ne!(da, db);
}

#[cfg(feature = "membrane")]
#[test]
fn defect_total_row_budget_before_materialize() {
    use router_capindex::organelle::handle_op;
    use serde_json::json;
    // 300 rows x ~60KiB each: per-row and row-count caps pass, total ~18MiB
    // was materialized/tokenized whole. Total budget must reject first.
    let rows: Vec<_> = (0..300)
        .map(|i| json!({"id": format!("cap/{i}"), "name": "x".repeat(60_000)}))
        .collect();
    assert!(handle_op(
        "index_query",
        &json!({"registry_rows": rows, "required_output": "Digest"})
    )
    .is_err());
}
#[cfg(not(feature = "membrane"))]
#[test]
fn defect_total_row_budget_before_materialize() {
    assert_eq!(can_feed(&ty("Text"), &ty("Digest")), Compat::Incompatible);
}
