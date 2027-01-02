use router_capindex::{
    build_index, can_feed, canonical_dump, is_check_for, load_sqlite, tokenize, write_sqlite,
    Capability, Compat, ContractKind, Coverage, Index, TypeExpr, TypedPort,
};
fn cap(id: &str) -> Capability {
    Capability {
        id: id.into(),
        name: "n".into(),
        state: "proven".into(),
        provider: "p".into(),
        transport: "t".into(),
        contract_kind: ContractKind::Typed,
        io_known: true,
        inputs: vec![],
        outputs: vec![],
        problem_classes: vec![],
        failure_conditions: vec![],
        failure_conditions_known: false,
        cautions: vec![],
        registry_contract: None,
        limitations: None,
    }
}
fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ci124-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[test]
fn valid_parse_feed_tokenize_preserved() {
    assert_eq!(
        TypeExpr::parse("Verified<Proposal<Text>>")
            .unwrap()
            .to_string(),
        "Verified<Proposal<Text>>"
    );
    assert_eq!(
        can_feed(
            &TypeExpr::Verified(Box::new(TypeExpr::Text)),
            &TypeExpr::Text
        ),
        Compat::Compatible
    );
    assert_eq!(
        tokenize("camelCase Digest"),
        vec!["camel", "case", "digest"]
    );
}
#[test]
fn defect_type_parse_canonical_and_echo_bounded() {
    for bad in [
        " Text",
        "Text ",
        "Proposal< Text >",
        "Proposal<Text> ",
        "text",
        "Text\u{200b}",
    ] {
        assert!(TypeExpr::parse(bad).is_err(), "{bad:?}");
    }
    let e = TypeExpr::parse(&format!("Nope\u{202e}{}", "x".repeat(300))).unwrap_err();
    assert!(!e.contains('\u{202e}'), "{e:?}");
    assert!(e.contains('\u{2026}'), "{e:?}");
    assert!(e.chars().count() < 140, "{e:?}");
}
#[test]
fn defect_verified_wrapper_feeds_and_unknown_check() {
    let vv = TypeExpr::Verified(Box::new(TypeExpr::Verified(Box::new(TypeExpr::Text))));
    let v = TypeExpr::Verified(Box::new(TypeExpr::Text));
    assert_eq!(can_feed(&vv, &v), Compat::Compatible);
    let vp = TypeExpr::Verified(Box::new(TypeExpr::Proposal(Box::new(TypeExpr::Text))));
    let p = TypeExpr::Proposal(Box::new(TypeExpr::Text));
    assert_eq!(can_feed(&vp, &p), Compat::Compatible);
    // Plain -> Verified still fabricates verification.
    assert_eq!(can_feed(&TypeExpr::Text, &v), Compat::Incompatible);
    // A check for Unknown discharges nothing.
    let mut checker = cap("cap/check");
    checker.inputs = vec![TypedPort {
        ty: TypeExpr::Proposal(Box::new(TypeExpr::Unknown)),
        provenance: "x".into(),
    }];
    checker.outputs = vec![
        TypedPort {
            ty: TypeExpr::Verified(Box::new(TypeExpr::Unknown)),
            provenance: "x".into(),
        },
        TypedPort {
            ty: TypeExpr::Verdict,
            provenance: "x".into(),
        },
    ];
    assert!(!is_check_for(&checker, &TypeExpr::Unknown));
}
#[test]
fn defect_tokenize_fullwidth_and_invisible_joiners() {
    assert_eq!(
        tokenize("\u{ff24}\u{ff49}\u{ff47}\u{ff45}\u{ff53}\u{ff54}"),
        vec!["digest"]
    );
    assert_eq!(tokenize("dig\u{200b}est"), vec!["digest"]);
    assert_eq!(tokenize("dig\u{00ad}est"), vec!["digest"]);
    assert_eq!(tokenize("sha\u{2060}256"), vec!["sha256"]);
}
#[test]
fn defect_empty_contract_sections_and_bidi_row_id() {
    let d = tmpdir("empty");
    std::fs::write(
        d.join("registry.jsonl"),
        "{\"id\":\"cap/a\",\"name\":\"a\",\"state\":\"proven\"}\n",
    )
    .unwrap();
    std::fs::write(
        d.join("drafts.jsonl"),
        "{\"id\":\"cap/a\",\"contract\":\"INPUTS: | OUTPUTS: text\"}\n",
    )
    .unwrap();
    let index = build_index(&d.join("registry.jsonl"), &d.join("drafts.jsonl")).unwrap();
    assert!(
        !index.capabilities[0].io_known,
        "empty INPUTS section is not known I/O"
    );
    std::fs::write(
        d.join("drafts.jsonl"),
        "{\"id\":\"cap/a\",\"contract\":\"INPUTS: text | OUTPUTS: \"}\n",
    )
    .unwrap();
    let index = build_index(&d.join("registry.jsonl"), &d.join("drafts.jsonl")).unwrap();
    assert!(!index.capabilities[0].io_known);
    // Bidi/invisible row ids are not identities.
    std::fs::write(
        d.join("registry.jsonl"),
        "{\"id\":\"cap/a\\u202e\",\"name\":\"a\"}\n",
    )
    .unwrap();
    std::fs::write(d.join("drafts.jsonl"), "").unwrap();
    assert!(build_index(&d.join("registry.jsonl"), &d.join("drafts.jsonl")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}
#[test]
fn defect_persistence_integrity() {
    let d = tmpdir("persist");
    // Loading a missing db must not create it.
    let missing = d.join("missing.sqlite");
    assert!(load_sqlite(&missing).is_err());
    assert!(!missing.exists(), "load created the file it failed to read");
    // Duplicate tags/ports dedupe in storage (pinned wave32); the
    // canonical dump must agree with the reload, not silently differ.
    let dest = d.join("index.sqlite");
    let mut c = cap("cap/a");
    c.problem_classes = vec!["text".into(), "text".into()];
    c.outputs = vec![
        TypedPort {
            ty: TypeExpr::Text,
            provenance: "one".into(),
        },
        TypedPort {
            ty: TypeExpr::Text,
            provenance: "one".into(),
        },
    ];
    let index = Index {
        capabilities: vec![c],
        coverage: Coverage::default(),
    };
    write_sqlite(&index, &dest).unwrap();
    let loaded = load_sqlite(&dest).unwrap();
    assert_eq!(
        canonical_dump(&index),
        canonical_dump(&loaded),
        "duplicate-bearing index dumps differently after round-trip"
    );
    // Canonical dump: an empty-string tag/failure is not an absent one.
    let mut with_empty = cap("cap/a");
    with_empty.problem_classes = vec!["".into()];
    with_empty.failure_conditions = vec!["".into()];
    let a = canonical_dump(&Index {
        capabilities: vec![with_empty],
        coverage: Coverage::default(),
    });
    let b = canonical_dump(&Index {
        capabilities: vec![cap("cap/a")],
        coverage: Coverage::default(),
    });
    assert_ne!(a, b, "empty-string entries vanished from the dump");
    let _ = std::fs::remove_dir_all(&d);
}
