//! Test denial semantics even on hosts where socket creation is forbidden.
//! This is additional coverage. The four-transport matrix remains mandatory.
use organelle_equivalence::*;

#[test]
fn native_mcp_and_rest_match_denial_receipts() {
    let root = std::env::temp_dir().join(format!("denial-in-process-{}", std::process::id()));
    let outbox = root.join("outbox");
    let cas = root.join("cas");
    let inside = root.join("ledger.jsonl");
    let outside = root.with_extension("outside").join("ledger.jsonl");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&outbox).unwrap();
    std::fs::create_dir(&cas).unwrap();
    // This test runs alone in its integration test binary.
    std::env::remove_var("MODEL_API_URL");
    let mut cases = build_hostile_cases(inside.to_str().unwrap(), outside.to_str().unwrap());
    assert_eq!(cases.len(), 13);
    // Narrow this additional test's scope explicitly. Keep the shared
    // corpus and the four-transport acceptance requirement unchanged.
    let undeclared = cases
        .iter_mut()
        .find(|c| c.name == "non-declared-transport")
        .unwrap();
    assert_eq!(undeclared.only, Some(&["unix_socket", "mcp", "rest"][..]));
    undeclared.only = Some(&["mcp", "rest"]);
    let outbox = outbox.to_str().unwrap();
    let cas = cas.to_str().unwrap();
    let mut adapters: Vec<Box<dyn TransportAdapter>> = vec![
        Box::new(NativeAdapter::new(outbox, cas)),
        Box::new(McpAdapter::new(outbox, cas)),
        Box::new(RestAdapter::new(outbox, cas)),
    ];
    let report = run_hostile_equivalence(&cases, &mut adapters);
    println!("{}", report.summary());
    std::fs::remove_dir_all(root).unwrap();
    assert!(report.all_green(), "{}", report.summary());
    // 11 common cases, 2 undeclared-transport denials, 1 positive control.
    assert_eq!(report.total_assertions(), 36);
    assert_eq!(report.transports.len(), 3);
    for t in report.transports {
        assert_eq!(t.passed, 12, "{}: {:?}", t.transport, t.failures);
    }
}
