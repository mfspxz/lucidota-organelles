//! nim296 row 61 wire/production-E2E (night lane O): host boundary
//! (principal registry + grant issue/verify + ceilings) through its
//! production consumer, the dispatcher binary. Same run request over
//! file and stdin transports yields equal admission/op identity;
//! removing `promote` from the operator principal's registered
//! ceiling is a receipted ASSEMBLY REFUSED denial (exit 2, Denied
//! pipeline_outcome in the temp ledger chain); replay against the
//! durable state is ALREADY_PERFORMED (restart/receipt preservation).
//! Throwaway grant key via env; temp ledger/effects only — the
//! proof-ledger repo and its dirty fixture are never touched.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("row61-wire-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn host_config(operator_caps: Value) -> Value {
    json!({
        "posture": "development",
        "key_id": "lane-o-key",
        "operator": "operator",
        "principal": "worker",
        "resource_policy_ref": "manifest:test",
        "promotion_capability": "grant:operator",
        "principals": [
            {"name": "operator", "display_name": "operator",
             "max_capabilities": operator_caps},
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

fn request() -> Value {
    json!({
        "brief_markdown": "correct evidence node 0",
        "constraint_log": {
            "version": 1, "seam": "injection",
            "injection": {"dst": 0, "message": {"Correct": {"new_value": 99}}}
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
    ledger: String,
}

fn run_dispatcher(base: &Path, name: &str, config: &Value, via_stdin: bool) -> RunOut {
    let dir = base.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("host.json");
    std::fs::write(&config_path, config.to_string()).unwrap();
    let req = request();
    let request_path = dir.join("request.json");
    std::fs::write(&request_path, req.to_string()).unwrap();
    let out_dir = dir.join("out");
    let request_arg = if via_stdin {
        "-".to_string()
    } else {
        request_path.to_string_lossy().into_owned()
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("run")
        .args(["--config", &config_path.to_string_lossy()])
        .args(["--request", &request_arg])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .args(["--out-dir", &out_dir.to_string_lossy()])
        .args(["--provenance", "operator"])
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if via_stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(req.to_string().as_bytes())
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
        ledger: std::fs::read_to_string(dir.join("ledger.jsonl")).unwrap_or_default(),
    }
}

#[test]
fn row61_host_boundary_ceiling_two_transports_denial_replay() {
    let base = tmpdir("ceiling");
    let full = host_config(json!(["packet.mint", "promote", "ledger.write"]));

    // File transport: principals registered, grant issued+verified
    // inside ceiling, run completes.
    let file_run = run_dispatcher(&base, "file", &full, false);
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

    // Stdin transport, fresh state: equal stable identity.
    let stdin_run = run_dispatcher(&base, "stdin", &full, true);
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

    // Comparator mutation / ceiling denial: operator ceiling without
    // `promote` — assembly refused, exit 2, denial receipted in the
    // ledger chain (not just stderr).
    let narrowed = host_config(json!(["packet.mint", "ledger.write"]));
    let denied = run_dispatcher(&base, "narrowed", &narrowed, false);
    assert_eq!(
        denied.code,
        Some(2),
        "report {} stderr {}",
        denied.report,
        denied.stderr
    );
    assert!(
        denied
            .stderr
            .contains("no promotion capability in its ceiling"),
        "stderr: {}",
        denied.stderr
    );
    assert!(
        denied.ledger.contains("\"outcome\":\"Denied\"")
            && denied
                .ledger
                .contains("no promotion capability in its ceiling"),
        "denial receipted in ledger: {}",
        denied.ledger
    );

    // Restart/replay against durable state: ALREADY_PERFORMED, same
    // identity, no second effect.
    let replay = run_dispatcher(&base, "file", &full, false);
    assert_eq!(replay.code, Some(0), "stderr: {}", replay.stderr);
    assert_eq!(
        replay.report["verdict"],
        json!("ALREADY_PERFORMED"),
        "{}",
        replay.report
    );
    assert_eq!(replay.report["op_identity"], file_run.report["op_identity"]);

    let _ = std::fs::remove_dir_all(&base);
}
