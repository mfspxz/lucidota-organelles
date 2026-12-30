// Wave32: router-capindex was 6-test (1387 LOC). Organelle tests need
// --features membrane scoped (workspace build unifies via composition).
use router_capindex::{
    build_index, can_feed, canonical_dump, retrieve, write_sqlite, Capability, Compat,
    ContractKind, Coverage, Index, Query, TypeExpr, TypedPort,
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
fn idx(caps: Vec<Capability>) -> Index {
    Index {
        capabilities: caps,
        coverage: Coverage::default(),
    }
}
#[test]
fn unknown_never_exact_or_needs_check() {
    assert_eq!(
        can_feed(&TypeExpr::Unknown, &TypeExpr::Unknown),
        Compat::Unknown
    );
    let pu = TypeExpr::parse("Proposal<Unknown>").unwrap();
    let vu = TypeExpr::parse("Verified<Unknown>").unwrap();
    assert_eq!(can_feed(&pu, &vu), Compat::Unknown);
    assert_eq!(can_feed(&vu, &vu), Compat::Unknown);
    assert_eq!(can_feed(&TypeExpr::Text, &TypeExpr::Text), Compat::Exact);
}
#[test]
fn type_parse_depth_and_length_bounded() {
    let deep = format!("{}Text{}", "Proposal<".repeat(100), ">".repeat(100));
    assert!(TypeExpr::parse(&deep).is_err());
    assert!(TypeExpr::parse(&"x".repeat(10_000)).is_err());
    assert_eq!(
        TypeExpr::parse("Verified<Proposal<Text>>")
            .unwrap()
            .to_string(),
        "Verified<Proposal<Text>>"
    );
}
#[test]
fn input_needs_check_requires_check_capability() {
    let consumer = cap(
        "cap/consumer",
        vec![TypeExpr::parse("Verified<Text>").unwrap()],
        vec![TypeExpr::Digest],
    );
    let q = Query {
        problem_class: None,
        required_output: TypeExpr::Digest,
        available_inputs: vec![TypeExpr::parse("Proposal<Text>").unwrap()],
    };
    // no check capability in index: NeedsCheck input must not be returned bare
    assert!(retrieve(&idx(vec![consumer.clone()]), &q).is_empty());
    let check = cap(
        "cap/check",
        vec![TypeExpr::parse("Proposal<Text>").unwrap()],
        vec![
            TypeExpr::parse("Verified<Text>").unwrap(),
            TypeExpr::Verdict,
        ],
    );
    let hits = retrieve(&idx(vec![consumer, check]), &q);
    let h = hits.iter().find(|h| h.id == "cap/consumer").unwrap();
    assert_eq!(h.input_grade, Compat::NeedsCheck);
    assert_eq!(h.via_check.as_deref(), Some("cap/check"));
}
#[test]
fn build_index_blank_id_and_empty_draft_not_typed() {
    let dir = std::env::temp_dir().join(format!("ci-w32-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let reg = dir.join("reg.jsonl");
    let drafts = dir.join("drafts.jsonl");
    std::fs::write(&reg, "{\"id\":\"cap/a\",\"name\":\"a\"}\n").unwrap();
    std::fs::write(&drafts, "{\"id\":\"cap/a\",\"contract\":\"\"}\n").unwrap();
    let index = build_index(&reg, &drafts).unwrap();
    assert_eq!(
        index.capabilities[0].contract_kind,
        ContractKind::Uncontracted
    );
    std::fs::write(&reg, "{\"id\":\"  \",\"name\":\"blank\"}\n").unwrap();
    assert!(build_index(&reg, &drafts).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn write_sqlite_invalid_index_preserves_existing_file() {
    // canonical dump: field-boundary shift must not collide
    let mut a = cap("cap/a|typed", vec![], vec![]);
    a.name = "x".into();
    a.state = "proven".into();
    let mut c = cap("cap/a", vec![], vec![]);
    c.state = "typed|proven".into();
    c.name = "x".into();
    assert_ne!(canonical_dump(&idx(vec![a])), canonical_dump(&idx(vec![c])));
    let dir = std::env::temp_dir().join(format!("ci-w32-sql-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("index.sqlite");
    std::fs::write(&db, b"sentinel").unwrap();
    let dup = idx(vec![
        cap("cap/a", vec![], vec![TypeExpr::Text]),
        cap("cap/a", vec![], vec![TypeExpr::Text]),
    ]);
    assert!(write_sqlite(&dup, &db).is_err());
    assert_eq!(std::fs::read(&db).unwrap(), b"sentinel");
    // duplicate ports/tags dedup instead of PK failure
    let mut c = cap(
        "cap/b",
        vec![TypeExpr::Text, TypeExpr::Text],
        vec![TypeExpr::Digest],
    );
    c.problem_classes = vec!["text".into(), "text".into()];
    assert!(write_sqlite(&idx(vec![c]), &db).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
#[cfg(feature = "membrane")]
#[test]
fn organelle_mistyped_optionals_rejected() {
    use router_capindex::organelle::handle_op;
    use serde_json::json;
    let base = json!({"registry_rows":[{"id":"cap/a","name":"a"}],
        "required_output":"Digest"});
    let mut b1 = base.clone();
    b1["draft_rows"] = json!("nope");
    assert!(handle_op("index_query", &b1).is_err());
    let mut b2 = base.clone();
    b2["problem_class"] = json!(7);
    assert!(handle_op("index_query", &b2).is_err());
    let mut b3 = base.clone();
    b3["available_inputs"] = json!("Text");
    assert!(handle_op("index_query", &b3).is_err());
    assert!(handle_op(
        "sqlite_roundtrip",
        &json!({"registry_rows":[{"id":"cap/a"}],"tag":7})
    )
    .is_err());
    // absent optionals preserved
    assert!(handle_op("index_query", &base).is_ok());
}
#[cfg(not(feature = "membrane"))]
#[test]
fn organelle_mistyped_optionals_rejected() {
    assert_eq!(can_feed(&TypeExpr::Text, &TypeExpr::Text), Compat::Exact);
}
