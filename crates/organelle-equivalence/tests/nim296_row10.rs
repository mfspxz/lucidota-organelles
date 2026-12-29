//! NIM-296 row 10 (C1+C2): harness wired via equivalence-check bin;
//! negative control proves the harness can go red.
use organelle_equivalence::*;

fn dirs(tag: &str) -> (String, String) {
    let base = std::env::temp_dir().join(format!("nim296-eq-{tag}-{}", std::process::id()));
    let outbox = base.join("outbox");
    let cas = base.join("cas");
    std::fs::create_dir_all(&outbox).unwrap();
    std::fs::create_dir_all(&cas).unwrap();
    (
        outbox.to_string_lossy().into_owned(),
        cas.to_string_lossy().into_owned(),
    )
}
fn kv_scenarios(expect_get: serde_json::Value) -> Vec<Scenario> {
    vec![
        Scenario {
            name: "kv-put",
            codon: "kv",
            op: "put",
            input: serde_json::json!({"key": "eq1", "value": {"n": 1}}),
            capabilities: vec!["kv.write".into()],
            expect: Expectation::Exact(serde_json::json!({"ok": true, "key": "eq1"})),
        },
        Scenario {
            name: "kv-get",
            codon: "kv",
            op: "get",
            input: serde_json::json!({"key": "eq1"}),
            capabilities: vec![],
            expect: Expectation::Exact(expect_get),
        },
    ]
}

#[test]
fn c1_r010_native_and_unix_agree_exact() {
    let (outbox, cas) = dirs("c1");
    let scenarios =
        kv_scenarios(serde_json::json!({"found": true, "key": "eq1", "value": {"n": 1}}));
    let mut adapters: Vec<Box<dyn TransportAdapter>> = vec![
        Box::new(NativeAdapter::new(&outbox, &cas)),
        Box::new(UnixAdapter::new(&outbox, &cas)),
    ];
    let report = run_equivalence(&scenarios, &mut adapters);
    assert!(
        report.cross_transport_diffs.is_empty(),
        "{:?}",
        report.cross_transport_diffs
    );
    assert!(report.all_green(), "{}", report.summary());
}

#[test]
fn c2_r010_wrong_expectation_goes_red_and_unknown_codon_refused() {
    // Mutation control: a stripped/wrong expected output must fail.
    let (outbox, cas) = dirs("c2");
    let scenarios = kv_scenarios(serde_json::json!({"found": false}));
    let mut adapters: Vec<Box<dyn TransportAdapter>> = vec![
        Box::new(NativeAdapter::new(&outbox, &cas)),
        Box::new(UnixAdapter::new(&outbox, &cas)),
    ];
    let report = run_equivalence(&scenarios, &mut adapters);
    assert!(!report.all_green(), "harness must detect wrong expectation");

    // Unknown codon refused on the transport, not silently ok.
    let (outbox, cas) = dirs("c2b");
    let scenarios = vec![Scenario {
        name: "unknown",
        codon: "zz",
        op: "get",
        input: serde_json::json!({}),
        capabilities: vec![],
        expect: Expectation::ErrContains("".into()),
    }];
    let mut adapters: Vec<Box<dyn TransportAdapter>> = vec![
        Box::new(NativeAdapter::new(&outbox, &cas)),
        Box::new(UnixAdapter::new(&outbox, &cas)),
    ];
    let report = run_equivalence(&scenarios, &mut adapters);
    assert!(report.all_green(), "{}", report.summary());
}
