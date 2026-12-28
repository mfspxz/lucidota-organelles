//! nim296 rows 62/63/65 wire/production-E2E (night lane K): the
//! dispatcher binary as composition root — request-file and stdin
//! (`--request -`) transports over one admission/seam path, equal
//! stable admission + operation identity, mutation, governed denial
//! (untrusted provenance), replay ALREADY_PERFORMED, and
//! crash-after-intent + reconcile. Development posture is named
//! explicitly in the host config; the grant key is a throwaway hex
//! env value. The dirty e2e-consumer fixture in this repo is another
//! lane's file and is not touched here.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("guardwire-wire-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn host_config() -> Value {
    json!({
        "posture": "development",
        "key_id": "lane-k-key",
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

/// One dispatcher run in its own state dir under `base`.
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

#[test]
fn row62_65_injection_two_transports_equal_identity_mutation_denial_replay() {
    let base = tmpdir("injection");
    let req = injection_request(99);

    // File transport.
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

    // Stdin transport, fresh state: same admission + operation identity.
    let stdin_run = run_dispatcher(&base, "stdin", &req, true, &[], &[]);
    assert_eq!(stdin_run.code, Some(0), "stderr: {}", stdin_run.stderr);
    assert_eq!(stdin_run.report["verdict"], json!("COMPLETED"));
    assert_eq!(
        file_run.report["admission_record_hash"],
        stdin_run.report["admission_record_hash"]
    );
    assert_eq!(
        file_run.report["op_identity"],
        stdin_run.report["op_identity"]
    );
    assert_eq!(
        file_run.report["final_values"],
        stdin_run.report["final_values"]
    );

    // Mutation: different correction, different identity.
    let mutated = run_dispatcher(&base, "mutated", &injection_request(100), false, &[], &[]);
    assert_eq!(mutated.code, Some(0), "stderr: {}", mutated.stderr);
    assert_ne!(
        mutated.report["op_identity"],
        file_run.report["op_identity"]
    );

    // Replay against the file run's durable state: ALREADY_PERFORMED,
    // no second effect. (Same state dir name reuses ledger+effects.)
    let replay = run_dispatcher(&base, "file", &req, false, &[], &[]);
    assert_eq!(replay.code, Some(0), "stderr: {}", replay.stderr);
    assert_eq!(
        replay.report["verdict"],
        json!("ALREADY_PERFORMED"),
        "{}",
        replay.report
    );

    // Governed denial: untrusted provenance never reaches the engine.
    let denied = run_dispatcher(
        &base,
        "denied",
        &req,
        false,
        &["--provenance", "untrusted"],
        &[],
    );
    // Last --provenance wins in the dispatcher's arg parse.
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

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row63_merge_seam_completes_with_independent_evidence() {
    let base = tmpdir("merge");
    let evidence_dir = base.join("evidence");
    std::fs::create_dir_all(&evidence_dir).unwrap();
    let artifact = b"independent evidence bytes";
    std::fs::write(evidence_dir.join("artifact.bin"), artifact).unwrap();
    std::fs::write(
        evidence_dir.join("index.json"),
        json!({"artifacts": [{"file": "artifact.bin", "issuer": "independent-issuer"}]})
            .to_string(),
    )
    .unwrap();
    let digest = ref_guards::replay::sha256_hex(artifact);
    let req = json!({
        "brief_markdown": "merge correction",
        "constraint_log": {
            "version": 1,
            "seam": "merge",
            "merge": {
                "proposer_id": 4294967295u64,
                "proposer_name": "host",
                "target": 0,
                "new_value": 42,
                "evidence_digests": [digest]
            }
        },
        "operation": {"kind": "ReceiptWrite", "path": "/data/out/report.json",
                      "content_sha256": "cd".repeat(32)},
        "claim_text": "merge applied"
    });
    let run = run_dispatcher(
        &base,
        "merge",
        &req,
        true,
        &["--evidence-dir", &evidence_dir.to_string_lossy()],
        &[],
    );
    assert_eq!(
        run.code,
        Some(0),
        "stderr: {} report: {}",
        run.stderr,
        run.report
    );
    assert_eq!(run.report["verdict"], json!("COMPLETED"), "{}", run.report);
    assert_eq!(
        run.report["evidence_verdict"],
        json!("Proven"),
        "{}",
        run.report
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row65_crash_after_intent_reconcile_names_orphan() {
    let base = tmpdir("crash");
    let req = injection_request(77);
    // Development-posture fault injection: abort after the durable
    // publication intent, before the effect (SIGABRT ~ SIGKILL here).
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

    // Reconcile in a fresh process names the orphaned intent and the
    // chain still verifies.
    let dir = base.join("crash");
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("reconcile")
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("PASS"), "reconcile chain verify: {text}");
    assert!(
        text.to_lowercase().contains("orphan"),
        "reconcile names orphaned intent: {text}"
    );

    let _ = std::fs::remove_dir_all(&base);
}
