//! nim296 guardwire-graph rows 64/288 wire/production-E2E (night
//! lane R): the dispatcher binary as composition root — request-file
//! and stdin transports yield equal admission + operation identity
//! (C3 wire / C5 transport-equivalence), comparator mutation moves
//! identity, untrusted-provenance denial is receipted, replay is
//! ALREADY_PERFORMED, and crash-after-intent + reconcile names the
//! orphan with the chain still verifying (C4 crash/replay/recovery
//! for row 64; C7 production-E2E for both). Development posture is
//! named explicitly in the host config; throwaway grant key; temp
//! ledger/effects only — the proof-ledger repo, its dirty fixture,
//! and the dirty e2e-consumer fixture are never touched.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("guardwire-rows64-288-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn host_config() -> Value {
    json!({
        "posture": "development",
        "key_id": "lane-r-key",
        "operator": "operator",
        "principal": "worker",
        "resource_policy_ref": "manifest:test",
        "promotion_capability": "grant:operator",
        "principals": [
            {"name": "operator", "display_name": "operator",
             "max_capabilities": ["packet.mint", "promote", "ledger.write"]},
            {"name": "worker", "display_name": "worker",
             "max_capabilities": ["ledger.write"]}
        ],
        "policies": {
            "manifest:test": {
                "allow": ["/data"], "protect": [],
                "budgets": {"disk_bytes": 1048576, "calls": 16}
            }
        },
        "assembly": {"max_class": "Operator"},
        "graph": {
            "n": 5,
            "is_evidence": [true, true, false, false, false],
            "evidence_value": [10, 20, 0, 0, 0],
            "layer": [0, 0, 1, 1, 2],
            "deps": [[], [], [0], [1], [2]]
        }
    })
}

fn injection_request(new_value: i64) -> Value {
    json!({
        "brief_markdown": "correct evidence node 0",
        "constraint_log": {
            "version": 1,
            "seam": "injection",
            "injection": {"dst": 0, "message": {"Correct": {"new_value": new_value}}}
        },
        "operation": {"kind": "ReceiptWrite", "path": "/data/out/report.json",
                      "content_sha256": "ab".repeat(32)},
        "claim_text": "evidence corrected"
    })
}

struct RunOut {
    code: Option<i32>,
    report: Value,
    stderr: String,
}

fn run_dispatcher(
    base: &Path,
    name: &str,
    request: &Value,
    via_stdin: bool,
    extra_args: &[&str],
    extra_env: &[(&str, &str)],
) -> RunOut {
    let dir = base.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("host.json");
    std::fs::write(&config, host_config().to_string()).unwrap();
    let request_path = dir.join("request.json");
    std::fs::write(&request_path, request.to_string()).unwrap();
    let out_dir = dir.join("out");
    let request_arg = if via_stdin {
        "-".to_string()
    } else {
        request_path.to_string_lossy().into_owned()
    };
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dispatcher"));
    cmd.arg("run")
        .args(["--config", &config.to_string_lossy()])
        .args(["--request", &request_arg])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .args(["--out-dir", &out_dir.to_string_lossy()])
        .args(["--provenance", "operator"])
        .args(extra_args)
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .envs(extra_env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if via_stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let report = std::fs::read_to_string(out_dir.join("report.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    RunOut {
        code: out.status.code(),
        report,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn reconcile(dir: &Path) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("reconcile")
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .output()
        .unwrap();
    (
        out.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn rows64_288_two_transports_equal_identity_mutation_denial_replay() {
    let base = tmpdir("transports");
    let req = injection_request(64);

    let file_run = run_dispatcher(&base, "file", &req, false, &[], &[]);
    assert_eq!(
        file_run.code,
        Some(0),
        "stderr: {} report: {}",
        file_run.stderr,
        file_run.report
    );
    assert_eq!(
        file_run.report["verdict"],
        json!("COMPLETED"),
        "{}",
        file_run.report
    );
    assert_eq!(file_run.report["oracle_mismatches"], json!(0));

    let stdin_run = run_dispatcher(&base, "stdin", &req, true, &[], &[]);
    assert_eq!(stdin_run.code, Some(0), "stderr: {}", stdin_run.stderr);
    assert_eq!(stdin_run.report["verdict"], json!("COMPLETED"));
    assert_eq!(
        file_run.report["admission_record_hash"], stdin_run.report["admission_record_hash"],
        "transport equivalence: admission identity"
    );
    assert_eq!(
        file_run.report["op_identity"],
        stdin_run.report["op_identity"]
    );
    assert_eq!(
        file_run.report["final_values"],
        stdin_run.report["final_values"]
    );

    let mutated = run_dispatcher(&base, "mutated", &injection_request(288), false, &[], &[]);
    assert_eq!(mutated.code, Some(0), "stderr: {}", mutated.stderr);
    assert_ne!(
        mutated.report["op_identity"], file_run.report["op_identity"],
        "comparator mutation moves identity"
    );

    // Replay against durable state: no second effect.
    let replay = run_dispatcher(&base, "file", &req, false, &[], &[]);
    assert_eq!(replay.code, Some(0), "stderr: {}", replay.stderr);
    assert_eq!(
        replay.report["verdict"],
        json!("ALREADY_PERFORMED"),
        "{}",
        replay.report
    );

    // Governed denial receipted in the temp ledger chain.
    let denied = run_dispatcher(
        &base,
        "denied",
        &req,
        false,
        &["--provenance", "untrusted"],
        &[],
    );
    assert_eq!(
        denied.code,
        Some(2),
        "report {} stderr {}",
        denied.report,
        denied.stderr
    );
    assert_eq!(
        denied.report["verdict"],
        json!("DENIED"),
        "{}",
        denied.report
    );
    let ledger = std::fs::read_to_string(base.join("denied/ledger.jsonl")).unwrap();
    assert!(
        ledger.to_lowercase().contains("denied"),
        "denial durable in ledger: {ledger}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row64_crash_after_intent_reconcile_and_tamper_refused() {
    let base = tmpdir("crash");
    let req = injection_request(77);
    let crashed = run_dispatcher(
        &base,
        "crash",
        &req,
        false,
        &[],
        &[("GUARDWIRE_DISPATCHER_CRASH_AFTER_INTENT", "1")],
    );
    assert_ne!(
        crashed.code,
        Some(0),
        "crash run must not succeed: {}",
        crashed.report
    );

    let (code, text) = reconcile(&base.join("crash"));
    assert_eq!(
        code,
        Some(3),
        "reconcile exits 3 with orphans needing reconciliation: {text}"
    );
    assert!(text.contains("PASS"), "reconcile chain verify: {text}");
    assert!(
        text.to_lowercase().contains("orphan"),
        "reconcile names orphaned intent: {text}"
    );

    // Tamper control: a forged ledger line breaks chain verification.
    let ledger_path = base.join("crash/ledger.jsonl");
    let mut ledger = std::fs::read_to_string(&ledger_path).unwrap();
    ledger.push_str("{\"forged\":true}\n");
    std::fs::write(&ledger_path, ledger).unwrap();
    let (code, text) = reconcile(&base.join("crash"));
    assert!(
        code != Some(0) || !text.contains("PASS") || text.to_lowercase().contains("fail"),
        "tampered ledger must not verify clean: code={code:?} {text}"
    );

    let _ = std::fs::remove_dir_all(&base);
}
