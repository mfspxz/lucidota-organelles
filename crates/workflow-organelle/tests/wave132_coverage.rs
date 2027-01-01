//! Wave132 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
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

fn manifest(name: &str, caps: &[&str]) -> OrganelleManifest {
    OrganelleManifest {
        name: name.into(),
        caps_provided: vec![],
        caps_required: caps.iter().map(|c| c.to_string()).collect(),
        inputs: vec![],
        outputs: vec![],
        receipt_kinds: vec!["step.done".into()],
        zoom: Zoom::L1Organelle,
        quarantine_policy: QuarantinePolicy::FailClosed,
    }
}

#[test]
fn valid_workflow_preserved_wave132() {
    let spec = demo_spec();
    let lowered = lower(&spec).unwrap();
    assert_eq!(lowered.manifests.len(), 3);
    let lifted = lift(
        "wf.lifted",
        &lowered.manifests,
        &[
            ("nim-hammer".into(), "receipt-keys".into()),
            ("receipt-keys".into(), "ratchet".into()),
        ],
        Dial::FORGE,
    );
    assert!(lifted.unknown_edges.is_empty());
    lower(&lifted.spec).unwrap();
    assert_eq!(
        cargo_wire_edges(
            "workflow-organelle",
            "[dependencies]\nreceipt-choke = { path = \"../rc\" }\n"
        ),
        vec![(
            "workflow-organelle".to_string(),
            "receipt-choke".to_string()
        )]
    );
}

#[test]
fn lift_quarantines_invalid_manifests_and_edges() {
    // lift copied manifests verbatim: duplicate names minted duplicate
    // step ids, cap.self.certify / bad caps entered the spec, and
    // duplicate/self/cycle edges were admitted, so the lifted spec
    // failed its own validate_spec (or self-certified).
    let mut dup = manifest("alpha", &["cap.alpha.exec"]);
    dup.caps_required.push("cap.alpha.exec".into());
    let manifests = vec![
        dup,
        manifest("alpha", &["cap.alpha.other"]),
        manifest("beta", &["cap.beta.exec"]),
        manifest("evil", &["cap.self.certify"]),
        manifest("bad cap", &["cap.bad.exec"]),
        manifest("gamma", &["not-a-cap"]),
    ];
    let edges = vec![
        ("alpha".into(), "beta".into()),
        ("alpha".into(), "beta".into()),
        ("beta".into(), "beta".into()),
        ("beta".into(), "alpha".into()),
        ("alpha".into(), "evil".into()),
        ("alpha".into(), "ghost".into()),
    ];
    let lifted = lift("wf.lifted", &manifests, &edges, Dial::FORGE);
    let ids: Vec<&str> = lifted.spec.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["alpha", "beta"], "invalid manifests lifted: {ids:?}");
    assert!(
        !lifted
            .spec
            .requires_caps
            .iter()
            .any(|c| c == "cap.self.certify"),
        "self-certify lifted"
    );
    lower(&lifted.spec).unwrap();
    // Every rejected edge is quarantined, none silently dropped.
    // Cycle quarantine is conservative en-masse (linear Kahn): both
    // alpha->beta and the cycle-closing beta->alpha are quarantined.
    assert_eq!(lifted.spec.edges.len(), 0, "{:?}", lifted.spec.edges);
    assert_eq!(lifted.unknown_edges.len(), 6, "{:?}", lifted.unknown_edges);
}

#[test]
fn cargo_wire_edges_table_dotted_quoted_renamed_multiline() {
    // Only bare `name = ...` lines under exactly [dependencies] were
    // seen: [dependencies.foo] tables, dotted keys, quoted keys and
    // package renames were missed or misnamed, and multiline inline
    // tables minted false deps from continuation lines.
    let toml = "\
[package]\nname = \"x\"\n\
[dependencies] # runtime\n\
receipt-choke = { path = \"../rc\" }\n\
'quoted-dep' = \"1\"\n\
dotted.workspace = true\n\
alias = { package = \"real-crate\", path = \"../real\" }\n\
multi = { path = \"../multi\",\n  features = [\"fast\"] }\n\
receipt-choke = { path = \"../rc\" }\n\
[dependencies.table-dep]\npath = \"../table\"\n\
[dependencies.renamed]\npackage = \"actual-crate\"\npath = \"../actual\"\n\
[dev-dependencies]\ndev-only = \"1\"\n";
    let edges = cargo_wire_edges("workflow-organelle", toml);
    let deps: Vec<&str> = edges.iter().map(|(_, d)| d.as_str()).collect();
    assert_eq!(
        deps,
        [
            "receipt-choke",
            "quoted-dep",
            "dotted",
            "real-crate",
            "multi",
            "table-dep",
            "actual-crate"
        ],
        "{edges:?}"
    );
    assert!(edges.iter().all(|(c, _)| c == "workflow-organelle"));
}

#[test]
fn run_control_reasons_validated() {
    // pause/quarantine/reset accepted empty, whitespace-only,
    // invisible-only and unbounded reasons; an invalid quarantine
    // reason still transitioned the run.
    let forge = preset_by_id("forge").unwrap();
    let mut run = RunControl::new(forge.floors);
    assert!(run.pause("").is_err(), "empty pause reason accepted");
    assert!(run.pause("   ").is_err(), "blank pause reason accepted");
    assert!(
        run.pause("\u{e0100}\u{3164}").is_err(),
        "invisible pause reason accepted"
    );
    assert!(
        run.pause(&"x".repeat(100_000)).is_err(),
        "unbounded pause reason accepted"
    );
    run.pause("operator hold").unwrap();
    run.resume().unwrap();
    let _ = run.quarantine("");
    assert!(
        format!("{run:?}").contains("Running"),
        "invalid quarantine transitioned: {run:?}"
    );
    assert!(
        run.reset("  ", false).is_err(),
        "blank reset reason accepted"
    );
    assert!(
        run.reset("\u{2800}", false).is_err(),
        "invisible reset reason accepted"
    );
    run.reset("nondeterminism fixed", false).unwrap();
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    // The wave97 invisible set let variation-selector supplement /
    // Hangul filler / braille blank mint lookalike identities and
    // leak through echoes; truncation had no marker.
    let mut spec = demo_spec();
    spec.steps[0].id = "attack\u{e0100}".into();
    spec.edges[0].0 = "attack\u{e0100}".into();
    assert!(lower(&spec).is_err(), "VS-supplement step id accepted");
    let mut spec = demo_spec();
    spec.steps[0].organelle = "nim\u{3164}-hammer".into();
    assert!(lower(&spec).is_err(), "Hangul-filler organelle accepted");
    let mut corpus = RatchetCorpus::new();
    assert!(
        corpus
            .add("receipt-keys", "replay\u{2800}", b"bad".to_vec(), [7u8; 32])
            .is_err(),
        "braille-blank vector accepted"
    );
    let op = format!("forge\u{e0100}{}", "y".repeat(100));
    match preset_by_id(&op).unwrap_err() {
        CompileError::UnknownPreset(s) => {
            assert!(!s.contains('\u{e0100}'), "invisible leaked: {s:?}");
            assert!(s.contains('\u{2026}'), "no marker: {s}");
        }
        other => panic!("wrong error {other:?}"),
    }
    const GOOD: &str = "schema_version=1\nrequire_quarantine=true\nforbid_self_promote=true\n[[preset]]\nid=\"forge.hammer\"\nzoom=\"L1_organelle\"\ndial=[15,65,20]\nmax_depth=3\nmax_calls=12\n";
    assert!(
        parse_presets_toml(&GOOD.replace("forge.hammer", "forge\u{e0100}.hammer")).is_err(),
        "VS-supplement preset id accepted"
    );
    let mut dual = DualCorpus::new();
    match dual.graduate(&format!("seed\u{3164}{}", "z".repeat(1000))) {
        Err(CompileError::UnknownPreset(s)) => {
            assert!(!s.contains('\u{3164}'), "invisible leaked: {s:?}");
            assert!(s.len() <= 200, "seed echo unbounded: {}", s.len());
        }
        other => panic!("wrong result {other:?}"),
    }
}

#[test]
fn preset_toml_numeric_spellings_and_row_cap() {
    // Rust integer parse accepts '+'-sign and leading-zero spellings,
    // so non-canonical preset numbers parsed; preset rows were
    // unbounded (duplicate scan quadratic in rows).
    const GOOD: &str = "schema_version=1\nrequire_quarantine=true\nforbid_self_promote=true\n[[preset]]\nid=\"forge.hammer\"\nzoom=\"L1_organelle\"\ndial=[15,65,20]\nmax_depth=3\nmax_calls=12\n";
    assert_eq!(parse_presets_toml(GOOD).unwrap().len(), 1);
    for bad in [
        GOOD.replace("max_depth=3", "max_depth=+3"),
        GOOD.replace("max_calls=12", "max_calls=012"),
        GOOD.replace("dial=[15,65,20]", "dial=[+15,65,20]"),
        GOOD.replace("dial=[15,65,20]", "dial=[015,65,20]"),
    ] {
        assert!(
            parse_presets_toml(&bad).is_err(),
            "non-canonical number accepted: {bad}"
        );
    }
    let mut many =
        String::from("schema_version=1\nrequire_quarantine=true\nforbid_self_promote=true\n");
    for i in 0..1025 {
        many.push_str(&format!(
            "[[preset]]\nid=\"p{i}\"\nzoom=\"L1_organelle\"\ndial=[15,65,20]\nmax_depth=3\nmax_calls=12\n"
        ));
    }
    assert!(
        parse_presets_toml(&many).is_err(),
        "1025 preset rows accepted"
    );
}
