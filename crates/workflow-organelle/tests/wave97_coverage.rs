//! Wave97 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use workflow_organelle::*;

fn step(id: &str, org: &str, caps: &[&str]) -> Step {
    Step {
        id: id.into(),
        organelle: org.into(),
        role: StepRole::Worker,
        requires_caps: caps.iter().map(|c| c.to_string()).collect(),
        emits_receipts: vec!["step.done".into()],
        quarantine_on_err: true,
        zoom: Zoom::L1Organelle,
    }
}

fn demo_spec() -> WorkflowSpec {
    WorkflowSpec {
        id: "wf.hammer.ratchet".into(),
        zoom: Zoom::L1Organelle,
        dial: Dial::FORGE,
        requires_caps: vec!["cap.hammer.exec".into(), "cap.ledger.append".into()],
        quarantine_policy: QuarantinePolicy::FailClosed,
        ratchet_out: Some("corpus/receipt-keys".into()),
        steps: vec![
            step("attack", "nim-hammer", &["cap.hammer.exec"]),
            step(
                "gate",
                "receipt-keys",
                &["cap.crypto.verify", "cap.ledger.append"],
            ),
            step("freeze", "ratchet", &["cap.ratchet.corpus"]),
        ],
        edges: vec![
            ("attack".into(), "gate".into()),
            ("gate".into(), "freeze".into()),
        ],
    }
}

#[test]
fn valid_workflow_preserved_wave97() {
    let spec = demo_spec();
    let lowered = lower(&spec).unwrap();
    assert_eq!(lowered.manifests.len(), 3);
    assert_eq!(lowered.tools.len(), 3);
    assert_eq!(lowered.spec_receipt_id, spec_receipt_id(&spec));
    let forge = preset_by_id("forge").unwrap();
    let m = RunMetrics {
        depth_used: 3,
        calls_used: 50,
        wall_ms: 1000,
        tokens_used: 1000,
        test_receipts: 1,
        ratchet_cases: 1,
        debt: DebtLedger::default(),
        distilled: 50,
        total_items: 100,
    };
    assert_eq!(evaluate_preset(forge, &m).verdict, Verdict::Pass);
    let mut corpus = RatchetCorpus::new();
    let id = corpus
        .add("receipt-keys", "replay", b"bad".to_vec(), [7u8; 32])
        .unwrap();
    corpus
        .add("receipt-keys", "replay", b"bad".to_vec(), [7u8; 32])
        .unwrap();
    assert_eq!(corpus.len(), 1);
    assert_eq!(id, sha256(b"bad"));
}

#[test]
fn cycle_check_not_quadratic_wave97() {
    // Kahn scan rescanned every edge for every popped node: a 150k-step
    // chain is ~10^10 edge visits and hung. Adjacency must make this
    // linear; the lowered result is exact.
    let n = 150_000usize;
    let spec = WorkflowSpec {
        id: "wf.chain".into(),
        zoom: Zoom::L1Organelle,
        dial: Dial::FORGE,
        requires_caps: vec![],
        quarantine_policy: QuarantinePolicy::FailClosed,
        ratchet_out: None,
        steps: (0..n).map(|i| step(&format!("s{i}"), "org", &[])).collect(),
        edges: (0..n - 1)
            .map(|i| (format!("s{i}"), format!("s{}", i + 1)))
            .collect(),
    };
    let lowered = lower(&spec).unwrap();
    assert_eq!(lowered.tools.len(), n);
    assert_eq!(lowered.manifests.len(), 1);
    // A back edge closing the chain is still a cycle.
    let mut cyclic = spec.clone();
    cyclic.edges.push((format!("s{}", n - 1), "s0".into()));
    assert_eq!(lower(&cyclic), Err(CompileError::CycleDetected));
}

#[test]
fn distill_pct_exact_at_huge_counts_wave97() {
    // saturating_mul(100) overflowed before the divide: distilled ==
    // total == u64::MAX scored 1% instead of 100% and failed the floor.
    let forge = preset_by_id("forge").unwrap();
    let m = RunMetrics {
        depth_used: 1,
        calls_used: 1,
        wall_ms: 1,
        tokens_used: 1,
        test_receipts: 1,
        ratchet_cases: 1,
        debt: DebtLedger::default(),
        distilled: u64::MAX,
        total_items: u64::MAX,
    };
    let ev = evaluate_preset(forge, &m);
    assert_eq!(ev.verdict, Verdict::Pass, "{:?}", ev.reasons);
    // Exact boundary: 1/3 distilled is 33%, below a 34% floor, above 33%.
    let mut m2 = m;
    m2.distilled = u64::MAX / 3;
    m2.total_items = u64::MAX;
    assert_eq!(evaluate_preset(forge, &m2).verdict, Verdict::Pass);
}

#[test]
fn identities_path_and_receipt_id_canonical_wave97() {
    // Padded/invisible identities minted lookalike steps; duplicate
    // caps/edges/receipt kinds and empty receipt kinds passed; the
    // ratchet path allowed backslash traversal and dot segments;
    // ratchet_out None and Some("") hashed identically.
    let mut spec = demo_spec();
    spec.steps[0].id = " attack".into();
    spec.edges[0].0 = " attack".into();
    assert!(lower(&spec).is_err(), "padded step id accepted");
    let mut spec = demo_spec();
    spec.steps[0].organelle = "nim\u{200b}-hammer".into();
    assert!(lower(&spec).is_err(), "invisible organelle accepted");
    let mut spec = demo_spec();
    spec.id = "wf\u{202e}.hammer".into();
    assert!(lower(&spec).is_err(), "bidi workflow id accepted");
    let mut spec = demo_spec();
    spec.requires_caps.push("cap.hammer.exec".into());
    assert!(lower(&spec).is_err(), "duplicate workflow cap accepted");
    let mut spec = demo_spec();
    spec.steps[0].requires_caps.push("cap.hammer.exec".into());
    assert!(lower(&spec).is_err(), "duplicate step cap accepted");
    let mut spec = demo_spec();
    spec.edges.push(("attack".into(), "gate".into()));
    assert!(lower(&spec).is_err(), "duplicate edge accepted");
    let mut spec = demo_spec();
    spec.steps[0].emits_receipts = vec!["".into()];
    assert!(lower(&spec).is_err(), "empty receipt kind accepted");
    let mut spec = demo_spec();
    spec.steps[0].emits_receipts = vec!["step.done".into(), "step.done".into()];
    assert!(lower(&spec).is_err(), "duplicate receipt kind accepted");
    for p in [
        "corpus\\..\\escape",
        "./corpus",
        "corpus/./x",
        "corpus/\u{202e}x",
    ] {
        let mut spec = demo_spec();
        spec.ratchet_out = Some(p.into());
        assert!(lower(&spec).is_err(), "ratchet path {p:?} accepted");
    }
    let mut none_spec = demo_spec();
    none_spec.ratchet_out = None;
    let mut empty_spec = demo_spec();
    empty_spec.ratchet_out = Some(String::new());
    assert_ne!(
        spec_receipt_id(&none_spec),
        spec_receipt_id(&empty_spec),
        "None and Some(\"\") ratchet_out collide"
    );
}

#[test]
fn corpus_readd_conflict_rejected_wave97() {
    // Idempotent re-add keyed only on reproducer bytes: the same
    // reproducer with a different crate/vector/receipt_hash was
    // silently dropped, keeping the first attribution.
    let mut corpus = RatchetCorpus::new();
    corpus
        .add("receipt-keys", "replay", b"bad".to_vec(), [7u8; 32])
        .unwrap();
    assert!(
        corpus
            .add("other-crate", "replay", b"bad".to_vec(), [7u8; 32])
            .is_err(),
        "conflicting crate_name silently ignored"
    );
    assert!(
        corpus
            .add("receipt-keys", "other-vector", b"bad".to_vec(), [7u8; 32])
            .is_err(),
        "conflicting vector silently ignored"
    );
    assert!(
        corpus
            .add("receipt-keys", "replay", b"bad".to_vec(), [9u8; 32])
            .is_err(),
        "conflicting receipt_hash silently ignored"
    );
    assert_eq!(corpus.len(), 1);
    // Empty reproducer / blank attribution are not a falsification case.
    assert!(corpus.add("c", "v", Vec::new(), [1u8; 32]).is_err());
    assert!(corpus.add("", "v", b"x".to_vec(), [1u8; 32]).is_err());
    assert!(corpus.add("c", " ", b"x".to_vec(), [1u8; 32]).is_err());
}

#[test]
fn preset_toml_strict_wave97() {
    // Missing zoom silently defaulted to L1; unclosed-quote ids and
    // bracketless dials parsed; error echoes were unbounded.
    const GOOD: &str = "schema_version=1\nrequire_quarantine=true\nforbid_self_promote=true\n[[preset]]\nid=\"forge.hammer\"\nzoom=\"L1_organelle\"\ndial=[15,65,20]\nmax_depth=3\nmax_calls=12\n";
    assert_eq!(parse_presets_toml(GOOD).unwrap().len(), 1);
    let no_zoom = GOOD.replace("zoom=\"L1_organelle\"\n", "");
    assert!(
        parse_presets_toml(&no_zoom).is_err(),
        "missing zoom defaulted"
    );
    let unclosed = GOOD.replace("id=\"forge.hammer\"", "id=\"forge.hammer");
    assert!(
        parse_presets_toml(&unclosed).is_err(),
        "unclosed id accepted"
    );
    let bracketless = GOOD.replace("dial=[15,65,20]", "dial=15,65,20");
    assert!(
        parse_presets_toml(&bracketless).is_err(),
        "bracketless dial accepted"
    );
    let padded = GOOD.replace("id=\"forge.hammer\"", "id=\" forge.hammer \"");
    assert!(parse_presets_toml(&padded).is_err(), "padded id accepted");
    let big = "x".repeat(100_000);
    let e = parse_presets_toml(&GOOD.replace("zoom=\"L1_organelle\"", &format!("zoom=\"{big}\"")))
        .unwrap_err();
    assert!(e.len() <= 200, "zoom echo unbounded: {}", e.len());
    let e = preset_by_id(&big).unwrap_err();
    match e {
        CompileError::UnknownPreset(s) => {
            assert!(s.len() <= 200, "preset echo unbounded: {}", s.len())
        }
        other => panic!("wrong error {other:?}"),
    }
}
