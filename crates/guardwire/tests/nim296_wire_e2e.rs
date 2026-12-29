//! nim296 rows 281/282 wire/production-E2E (night lane N part 2):
//! the production `guardwire` binary driven as a real child process.
//! Row 282 guardwire: clean scenario COMPLETED (zero LLM calls),
//! injection scenario DENIED, tampered-snapshot mutation
//! BLOCKED_AT_REPLAY, cold `verify` over the persisted run against
//! the pinned head/count anchor (restart path), truncated-anchor
//! refusal. Row 281 ref-guards: the kernel has no organelle/codon of
//! its own — this binary is its production consumer (clarify ->
//! replay -> packet -> taint/attest -> workflow -> pipeline ->
//! claim/promotion -> chained receipts), and the Full36
//! publication-fence seam is wire-proven in the surface MCP/REST
//! Full36 e2e files. Scenario secrets are the shipped fixture data.
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn run_scenario(root: &PathBuf, name: &str) -> (i32, Value) {
    let scenario = format!("{}/scenarios/{name}", env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_guardwire"))
        .arg(&scenario)
        .arg("--root")
        .arg(root)
        .arg("--out")
        .arg(root.join("report.json"))
        .output()
        .expect("spawn guardwire");
    let report: Value = std::fs::read_to_string(root.join("report.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    (out.status.code().unwrap_or(-1), report)
}

#[test]
fn rows281_282_guardwire_binary_wire_denial_verify_restart() {
    let base = std::env::temp_dir().join(format!("guardwire-n-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);

    // Clean: COMPLETED, zero LLM, chained receipts with pinned head.
    let clean = base.join("clean");
    std::fs::create_dir_all(&clean).unwrap();
    let (code, report) = run_scenario(&clean, "01-clean.json");
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["verdict"], "COMPLETED", "{report}");
    assert_eq!(report["llm_calls"], 0);
    let head = report["head_hash"].as_str().unwrap().to_string();
    let count = report["receipts"].as_array().unwrap().len();
    assert!(count > 0 && head.len() == 64, "{report}");

    // Cold verify (restart path): persisted chain vs pinned anchor.
    let verify = Command::new(env!("CARGO_BIN_EXE_guardwire"))
        .arg("verify")
        .arg(&clean)
        .arg(&head)
        .arg(count.to_string())
        .output()
        .expect("spawn guardwire verify");
    assert_eq!(
        verify.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    // Truncated anchor refused, wrong head refused.
    for (h, c) in [
        (head.as_str(), count - 1),
        ("00".repeat(32).as_str(), count),
    ] {
        let bad = Command::new(env!("CARGO_BIN_EXE_guardwire"))
            .arg("verify")
            .arg(&clean)
            .arg(h)
            .arg(c.to_string())
            .output()
            .expect("spawn guardwire verify bad anchor");
        assert_ne!(bad.status.code(), Some(0), "anchor {h} {c} must refuse");
    }

    // Denial: injection scenario DENIED with nonzero exit, receipted.
    let inj = base.join("injection");
    std::fs::create_dir_all(&inj).unwrap();
    let (code, report) = run_scenario(&inj, "02-injection.json");
    assert_ne!(code, 0);
    assert_eq!(report["verdict"], "DENIED", "{report}");
    assert!(
        !report["receipts"].as_array().unwrap().is_empty(),
        "denial receipted: {report}"
    );

    // Comparator mutation: tampered snapshot moves the verdict.
    let tamp = base.join("tampered");
    std::fs::create_dir_all(&tamp).unwrap();
    let (code, report) = run_scenario(&tamp, "04-tampered-snapshot.json");
    assert_ne!(code, 0);
    assert_eq!(report["verdict"], "BLOCKED_AT_REPLAY", "{report}");

    let _ = std::fs::remove_dir_all(&base);
}
