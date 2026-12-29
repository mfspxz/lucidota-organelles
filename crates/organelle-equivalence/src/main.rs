//! equivalence-check — NIM-296 row 10 wiring: the equivalence harness was
//! library+tests only (no dependent crate, no bin; adjudication DISPROVEN
//! for the wiring claim). This binary is the production-invokable
//! consumer: it runs the full scenario suite across native/unix/MCP/REST
//! adapters and exits nonzero unless every transport agrees.
//!
//! Usage: equivalence-check [workdir]   (default: temp dir, removed after)

use organelle_equivalence::*;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    let base = match &arg {
        Some(d) => std::path::PathBuf::from(d),
        None => std::env::temp_dir().join(format!("equivalence-check-{}", std::process::id())),
    };
    let outbox = base.join("outbox");
    let cas = base.join("cas");
    for d in [&base, &outbox, &cas] {
        if let Err(e) = std::fs::create_dir_all(d) {
            eprintln!("equivalence-check: cannot create {}: {e}", d.display());
            return ExitCode::from(2);
        }
    }
    // Deterministic stub mode for model-call on every transport.
    std::env::remove_var("MODEL_API_URL");
    let port = spawn_fixture_server();
    let url = format!("http://127.0.0.1:{port}/");
    let ledger = base.join("eq.jsonl").to_string_lossy().into_owned();
    let outbox_s = outbox.to_string_lossy().into_owned();
    let cas_s = cas.to_string_lossy().into_owned();
    let scenarios = build_scenarios(&url, &ledger, &outbox_s);
    let mut adapters: Vec<Box<dyn TransportAdapter>> = vec![
        Box::new(NativeAdapter::new(&outbox_s, &cas_s)),
        Box::new(UnixAdapter::new(&outbox_s, &cas_s)),
        Box::new(McpAdapter::new(&outbox_s, &cas_s)),
        Box::new(RestAdapter::new(&outbox_s, &cas_s)),
    ];
    let report = run_equivalence(&scenarios, &mut adapters);
    println!("{}", report.summary());
    if arg.is_none() {
        let _ = std::fs::remove_dir_all(&base);
    }
    if report.all_green() && report.cross_transport_diffs.is_empty() {
        println!(
            "equivalence-check: GREEN ({} assertions)",
            report.total_assertions()
        );
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "equivalence-check: RED diffs={:?}",
            report.cross_transport_diffs
        );
        ExitCode::from(1)
    }
}
