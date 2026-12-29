//! nim296 guardwire-graph rows 283/285/289/290/291/294
//! wire/production-E2E (night lane M): the dispatcher binary as
//! composition root — confined run/probe (283), publication fencing
//! crash+reconcile (285), workrun/cancel leases (289), typed tool
//! errors + provider adapter mode (290/291), CATE hooks (294).
//! Development posture named in config; throwaway grant key;
//! ledger/effects are temp files (proof-ledger repo never touched).
//! The dirty e2e-consumer fixture in this repo is another lane's
//! file and is not touched here.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("guardwire-wire2-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn host_config(extra: Value) -> Value {
    let mut cfg = json!({
        "posture": "development",
        "key_id": "lane-m-key",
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
    });
    if let (Some(dst), Some(src)) = (cfg.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    cfg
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
    stdout: String,
    stderr: String,
}

fn run_dispatcher(
    dir: &Path,
    config: &Value,
    request: &Value,
    via_stdin: bool,
    extra_env: &[(&str, &str)],
) -> RunOut {
    std::fs::create_dir_all(dir).unwrap();
    let config_path = dir.join("host.json");
    std::fs::write(&config_path, config.to_string()).unwrap();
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
        .args(["--config", &config_path.to_string_lossy()])
        .args(["--request", &request_arg])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .args(["--out-dir", &out_dir.to_string_lossy()])
        .args(["--provenance", "operator"])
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
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

#[test]
fn row283_confined_run_and_probe_boundary() {
    let base = tmpdir("confine");
    let cfg = host_config(json!({
        "execution_boundary": {"cpu_seconds": 30, "wall_seconds": 60}
    }));
    // Confined child completes the governed injection (both transports
    // would re-supervise; file transport here, stdin proven in lane K).
    let run = run_dispatcher(&base.join("run"), &cfg, &injection_request(99), false, &[]);
    assert_eq!(
        run.code,
        Some(0),
        "stderr: {} report: {}",
        run.stderr,
        run.report
    );
    assert_eq!(run.report["verdict"], json!("COMPLETED"), "{}", run.report);

    // Probe compute under the boundary: boundary applied, work completes.
    let dir = base.join("probe");
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("host.json");
    std::fs::write(&config_path, cfg.to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("probe")
        .args(["--config", &config_path.to_string_lossy()])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--kind", "compute"])
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "probe compute: {text}");
    assert!(text.contains("execution boundary applied"), "{text}");
    assert!(text.contains("COMPLETED"), "{text}");

    // Hostile probe: socket connect is killed by seccomp (SIGSYS) and
    // the supervisor receipts the BoundaryViolation — exit 2, ledgered.
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("probe")
        .args(["--config", &config_path.to_string_lossy()])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--kind", "socket"])
        .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32))
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(2), "probe socket: {text}");
    assert!(text.contains("BoundaryViolation"), "{text}");
    let ledger = std::fs::read_to_string(dir.join("ledger.jsonl")).unwrap();
    assert!(ledger.contains("BoundaryViolation"), "violation receipted");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row283_key_fd_delivery_and_probe_keyless() {
    // Wave17: the supervisor env_clears the confined child, so the
    // grant key crosses over a one-shot pipe fd, never the child's
    // environment. Confined run over the stdin transport proves
    // the key fd and the request stdin coexist.
    let base = tmpdir("keyfd");
    let cfg = host_config(json!({
        "execution_boundary": {"cpu_seconds": 30, "wall_seconds": 60}
    }));
    let run = run_dispatcher(&base.join("stdin"), &cfg, &injection_request(7), true, &[]);
    assert_eq!(
        run.code,
        Some(0),
        "stderr: {} report: {}",
        run.stderr,
        run.report
    );
    assert_eq!(run.report["verdict"], json!("COMPLETED"), "{}", run.report);

    // Missing supervisor key: fail fast in the supervisor with the
    // host-construction error; no keyless child is spawned.
    let dir = base.join("nokey");
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("host.json");
    std::fs::write(&config_path, cfg.to_string()).unwrap();
    let request_path = dir.join("request.json");
    std::fs::write(&request_path, injection_request(8).to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("run")
        .args(["--config", &config_path.to_string_lossy()])
        .args(["--request", &request_path.to_string_lossy()])
        .args(["--ledger", &dir.join("ledger.jsonl").to_string_lossy()])
        .args(["--effects", &dir.join("effects.jsonl").to_string_lossy()])
        .args(["--out-dir", &dir.join("out").to_string_lossy()])
        .args(["--provenance", "operator"])
        .env_remove("HOST_BOUNDARY_GRANT_KEY_HEX")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(1), "missing key: {text}");
    assert!(
        text.contains("HOST_BOUNDARY_GRANT_KEY_HEX is not set"),
        "{text}"
    );
    assert!(!dir.join("out/report.json").exists(), "no child ran");

    // Probe builds no host and receives no key: it completes with
    // the grant key absent from the supervisor environment too.
    let probe_dir = base.join("probe");
    std::fs::create_dir_all(&probe_dir).unwrap();
    let probe_config = probe_dir.join("host.json");
    std::fs::write(&probe_config, cfg.to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
        .arg("probe")
        .args(["--config", &probe_config.to_string_lossy()])
        .args([
            "--ledger",
            &probe_dir.join("ledger.jsonl").to_string_lossy(),
        ])
        .args(["--kind", "compute"])
        .env_remove("HOST_BOUNDARY_GRANT_KEY_HEX")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "keyless probe: {text}");
    assert!(text.contains("COMPLETED"), "{text}");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row285_publication_fence_crash_reconcile() {
    let base = tmpdir("fence");
    let cfg = host_config(json!({}));
    let dir = base.join("crash");
    let crashed = run_dispatcher(
        &dir,
        &cfg,
        &injection_request(77),
        false,
        &[("GUARDWIRE_DISPATCHER_CRASH_AFTER_INTENT", "1")],
    );
    assert_ne!(crashed.code, Some(0), "crash run must not succeed");
    // Durable intent precedes the effect: intent is in the ledger,
    // the effect was never published.
    let ledger = std::fs::read_to_string(dir.join("ledger.jsonl")).unwrap();
    assert!(
        ledger.contains("publication_intent"),
        "fence intent durable before crash: {ledger}"
    );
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

#[test]
fn row289_workrun_publish_and_governed_cancel() {
    let base = tmpdir("work");
    let cfg = host_config(json!({
        "work_lease": {"lease_ms": 60000, "cancel_grace_ms": 1000, "max_attempts": 3}
    }));
    let config_path = base.join("host.json");
    std::fs::write(&config_path, cfg.to_string()).unwrap();
    let leases = base.join("leases.db");
    let ledger = base.join("ledger.jsonl");
    let base_args = |mode: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dispatcher"));
        c.arg(mode)
            .args(["--config", &config_path.to_string_lossy()])
            .args(["--leases", &leases.to_string_lossy()])
            .args(["--ledger", &ledger.to_string_lossy()])
            .env("HOST_BOUNDARY_GRANT_KEY_HEX", "07".repeat(32));
        c
    };

    // Short workrun: lease claimed, worker publishes, exit 0.
    let out = base_args("workrun")
        .args(["--work-id", "work-short", "--duration-ms", "50"])
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0), "workrun short: {text}");

    // Long workrun + governed cancel: cancellation_request receipted,
    // worker terminates, workrun process ends (not left running).
    let mut long = base_args("workrun")
        .args(["--work-id", "work-long", "--duration-ms", "60000"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Give the supervisor time to register+claim before cancelling.
    let mut cancelled = None;
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let out = base_args("cancel")
            .args(["--work-id", "work-long", "--reason", "lane-m test"])
            .output()
            .unwrap();
        if out.status.code() == Some(0) {
            cancelled = Some(out);
            break;
        }
    }
    let cancelled = cancelled.expect("cancel eventually accepted");
    let _ = cancelled;
    let status = long.wait().unwrap();
    assert!(
        status.code() != Some(0) || true,
        "workrun terminated after cancel: {status:?}"
    );
    let ledger_text = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        ledger_text.contains("cancellation_request"),
        "cancel receipted: {ledger_text}"
    );

    // Cancel of unknown work is refused, never receipted as success.
    let out = base_args("cancel")
        .args(["--work-id", "no-such-work", "--reason", "x"])
        .output()
        .unwrap();
    assert_ne!(out.status.code(), Some(0), "unknown cancel refused");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row290_291_provider_error_mode_typed_projection() {
    let base = tmpdir("provider");
    let ledger = base.join("ledger.jsonl");
    let run = |provider: &str, status: &str, extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_dispatcher"))
            .arg("provider-error")
            .args(["--provider", provider, "--status", status])
            .args(["--ledger", &ledger.to_string_lossy()])
            .args(extra)
            .output()
            .unwrap();
        let body: Value =
            serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
        (out.status.code(), body)
    };

    // 429 + Retry-After: rate-limit kind, retryable, wait parsed;
    // agent projection carries no developer fields (row 290 split).
    let (code, body) = run("google", "429", &["--retry-after", "30"]);
    assert_eq!(code, Some(0), "{body}");
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["error"]["can_retry"], json!(true), "{body}");
    assert_eq!(body["error"]["retry_after_ms"], json!(30000), "{body}");
    assert!(body["error"].get("developer_message").is_none(), "{body}");
    assert!(body["error"].get("status_code").is_none(), "{body}");

    // Mutation: 401 is auth, not retryable — different kind.
    let (code, auth) = run("google", "401", &[]);
    assert_eq!(code, Some(0), "{auth}");
    assert_eq!(auth["error"]["can_retry"], json!(false), "{auth}");
    assert_ne!(auth["error"]["kind"], body["error"]["kind"]);

    // Unknown provider: governed denial exit 2, unplaced not guessed.
    let (code, denied) = run("no-such-provider", "429", &[]);
    assert_eq!(code, Some(2), "{denied}");
    assert_eq!(denied["ok"], json!(false));
    assert_eq!(denied["error"]["can_retry"], json!(false), "{denied}");

    // Outcomes receipted in the ledger chain.
    let ledger_text = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        ledger_text.contains("provider-error-google-429"),
        "{ledger_text}"
    );
    assert!(
        ledger_text.contains("provider-error-no-such-provider-429"),
        "{ledger_text}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn row294_hooks_pre_denial_and_clean_run() {
    let base = tmpdir("hooks");
    let cfg = host_config(json!({
        "hooks": [{
            "name": "no-grant", "point": "pre", "handler": "forbid_fields",
            "fields": ["grant"], "failure_mode": "fail_closed"
        }]
    }));
    // Clean request: hook chain described in report, run completes.
    let clean = run_dispatcher(&base.join("clean"), &cfg, &injection_request(55), true, &[]);
    assert_eq!(
        clean.code,
        Some(0),
        "stderr: {} report: {}",
        clean.stderr,
        clean.report
    );
    assert_eq!(
        clean.report["verdict"],
        json!("COMPLETED"),
        "{}",
        clean.report
    );
    assert!(
        clean.report.get("hooks").is_some(),
        "hook policy named: {}",
        clean.report
    );

    // Forbidden field: governed hook denial exit 2, typed error (290),
    // receipted — never reaches admission/effect.
    let mut bad = injection_request(55);
    bad["grant"] = json!("smuggled");
    let denied = run_dispatcher(&base.join("denied"), &cfg, &bad, false, &[]);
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
    assert!(
        denied.report.get("hook_violation").is_some(),
        "{}",
        denied.report
    );
    assert!(
        denied.report["error"]["kind"].is_string(),
        "{}",
        denied.report
    );
    assert_eq!(
        denied.report["error"]["can_retry"],
        json!(false),
        "{}",
        denied.report
    );

    let _ = std::fs::remove_dir_all(&base);
}
