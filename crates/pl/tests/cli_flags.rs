//! CLI flag wiring for `pl project op=build` (SPEC-GAP-PL-010, wave-40
//! pl-010-cli-flags): `no_full_fallback=` and `force_full=` k=v flags
//! overriding the library defaults (loud fallback, incremental).
//!
//! All builds run against scratch ledgers/projections under the system
//! temp dir; `PL_LEDGER` is pointed at a scratch path so no test can ever
//! touch the production ledger.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn pl_bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_pl")).to_path_buf()
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pl-flags-test-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write_ledger(dir: &Path, name: &str, recs: &[Value]) -> PathBuf {
    let p = dir.join(name);
    let mut s = String::new();
    for r in recs {
        s.push_str(&serde_json::to_string(r).unwrap());
        s.push('\n');
    }
    std::fs::write(&p, s).unwrap();
    p
}

fn fixture_records() -> Vec<Value> {
    vec![
        json!({"kind":"claim","id":"c1","subject":"s","text":"t",
               "observed_at":"2026-10-08T22:00:00Z","hash":"h1"}),
        json!({"kind":"assertion","claim_id":"c1","state":"implemented",
               "evidence":"e1","observed_at":"2026-10-08T22:00:01Z","hash":"h2"}),
        json!({"kind":"verification","claim_id":"c1","result":"pass",
               "exit_code":0,"duration_ms":5,
               "observed_at":"2026-10-08T22:00:03Z","hash":"h3"}),
    ]
}

fn build(dir: &Path, ledger: &Path, out: &Path, extra: &[&str]) -> Output {
    let mut cmd = Command::new(pl_bin());
    cmd.arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", ledger.display()))
        .arg(format!("out={}", out.display()));
    for e in extra {
        cmd.arg(e);
    }
    // scratch-only: project never reads PL_LEDGER, but keep it explicit.
    cmd.env("PL_LEDGER", dir.join("scratch-ledger.jsonl"));
    cmd.output().unwrap()
}

/// Tamper the checkpoint tip so the continuity check fails.
fn tamper_tip(out: &Path) {
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap();
    doc["_meta"]["ledger_hash"] = json!("tampered-tip-000000000000");
    std::fs::write(out, serde_json::to_string(&doc).unwrap()).unwrap();
}

fn record_count(out: &Path) -> u64 {
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap();
    doc["_meta"]["ledger_records"].as_u64().unwrap()
}

// --- force_full -------------------------------------------------------------

#[test]
fn t010_1_force_full_rebuilds() {
    let d = tmpdir("force-full");
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let out = d.join("proj.json");

    let st = build(&d, &lp, &out, &[]);
    assert!(st.status.success(), "initial build failed");

    // Second build with no changes: NoOp ("nothing to do" on stderr).
    let st = build(&d, &lp, &out, &[]);
    assert!(st.status.success());
    assert!(
        String::from_utf8_lossy(&st.stderr).contains("nothing to do"),
        "expected NoOp, stderr was: {}",
        String::from_utf8_lossy(&st.stderr)
    );

    // force_full=1 rebuilds from scratch instead of no-op'ing.
    let st = build(&d, &lp, &out, &["force_full=1"]);
    assert!(st.status.success(), "force_full build failed");
    assert!(
        String::from_utf8_lossy(&st.stdout).contains("built"),
        "expected a real build, stdout was: {}",
        String::from_utf8_lossy(&st.stdout)
    );
    assert_eq!(record_count(&out), 3);
}

// --- no_full_fallback --------------------------------------------------------

#[test]
fn t010_2_no_full_fallback_refuses() {
    let d = tmpdir("no-fallback");
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let out = d.join("proj.json");

    let st = build(&d, &lp, &out, &[]);
    assert!(st.status.success(), "initial build failed");

    // Default (library work-order default): loud full-replay fallback.
    tamper_tip(&out);
    let st = build(&d, &lp, &out, &[]);
    assert!(st.status.success(), "fallback build should succeed");
    assert!(
        String::from_utf8_lossy(&st.stderr).contains("CONTINUITY CHECK FAILED"),
        "expected loud fallback, stderr was: {}",
        String::from_utf8_lossy(&st.stderr)
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(doc["_meta"]["rebuilt_from"], json!("full"));

    // no_full_fallback=1: hard refusal, exit 3 (continuity error).
    tamper_tip(&out);
    let st = build(&d, &lp, &out, &["no_full_fallback=1"]);
    assert_eq!(
        st.status.code(),
        Some(3),
        "expected exit 3, got {:?}: {}",
        st.status.code(),
        String::from_utf8_lossy(&st.stderr)
    );
}

// --- fail-closed flag parsing -------------------------------------------------

#[test]
fn t010_3_bad_flag_value_is_usage_error() {
    let d = tmpdir("bad-flag");
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let out = d.join("proj.json");

    for bad in ["no_full_fallback=maybe", "force_full=2.5", "force_full="] {
        let st = build(&d, &lp, &out, &[bad]);
        assert_eq!(
            st.status.code(),
            Some(2),
            "flag {} should be a usage error, got {:?}",
            bad,
            st.status.code()
        );
    }
    // accepted spellings
    for good in [
        "no_full_fallback=0",
        "force_full=false",
        "no_full_fallback=NO",
    ] {
        let st = build(&d, &lp, &out, &[good]);
        assert!(
            st.status.success(),
            "flag {} should be accepted: {}",
            good,
            String::from_utf8_lossy(&st.stderr)
        );
    }
}
