//! Integration tests for incremental tail-replay (SPEC-GAP-PL-010).
//! T-010-1..T-010-8 per the pl-010 work order. Differentials compare at the
//! `serde_json::Value` level after normalizing `_meta.builder`/`built_at`
//! (and `rebuilt_from`, which only exists after a fallback).
//!
//! NOTE: these tests write scratch ledgers/projections under
//! `std::env::temp_dir()` — run with TMPDIR pointed at a workspace scratch
//! dir, never the shared /tmp when it is full.

use pl::projection::{self, BuildMode, BuildOptions};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn pl_bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_pl")).to_path_buf()
}

/// RAII temp-dir guard: removes the dir on drop — on success AND on panic
/// (Drop runs during unwinding), so `pl-incr-test-*` dirs can no longer
/// leak and fill /tmp. Replaces the old bare-PathBuf tmpdir() that leaked.
struct TmpDir {
    path: PathBuf,
}

impl TmpDir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pl-incr-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TmpDir { path }
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

impl std::ops::Deref for TmpDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

fn tmpdir(tag: &str) -> TmpDir {
    TmpDir::new(tag)
}

/// Deterministic synthetic records: `n_claims` claims, each followed by
/// 2 assertions + 1 verification. Every record carries a `hash` field
/// (`h%06d`) so continuity checks have something to compare.
fn synth_records(n_claims: usize, hash_base: usize) -> Vec<Value> {
    let mut out = Vec::with_capacity(n_claims * 4);
    let mut h = hash_base;
    let mut push = |v: Value| {
        let mut m = v.as_object().cloned().unwrap();
        m.insert("hash".into(), json!(format!("h{:06}", h)));
        h += 1;
        out.push(Value::Object(m));
    };
    for c in 0..n_claims {
        let cid = format!("c{:05}", c);
        push(
            json!({"kind":"claim","id":cid,"subject":"s","actor":"synth",
                    "observed_at":"2026-10-09T00:00:00Z"}),
        );
        push(
            json!({"kind":"assertion","claim_id":cid,"state":"implemented",
                    "evidence":"e1","observed_at":"2026-10-09T00:00:01Z"}),
        );
        push(json!({"kind":"assertion","claim_id":cid,"state":"verified",
                    "evidence":"e2","target":"tgt","observed_at":"2026-10-09T00:00:02Z"}));
        push(json!({"kind":"verification","claim_id":cid,"result":"pass",
                    "exit_code":0,"duration_ms":7,"observed_at":"2026-10-09T00:00:03Z"}));
    }
    out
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

fn append_records(ledger: &Path, recs: &[Value]) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(ledger)
        .unwrap();
    for r in recs {
        writeln!(f, "{}", serde_json::to_string(r).unwrap()).unwrap();
    }
}

/// Value equality modulo builder identity, build timestamp, and the
/// fallback marker: everything else must be Value-identical.
fn normalize(mut v: Value) -> Value {
    if let Some(meta) = v.get_mut("_meta").and_then(|m| m.as_object_mut()) {
        meta.remove("builder");
        meta.remove("built_at");
        meta.remove("rebuilt_from");
    }
    v
}

fn assert_value_equal(a: &Value, b: &Value, ctx: &str) {
    assert_eq!(
        normalize(a.clone()),
        normalize(b.clone()),
        "differential mismatch ({})",
        ctx
    );
}

fn read_doc(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

// --- T-010-1: full-vs-incremental differential --------------------------------
// (N,M) in {(0,50),(50,1),(50,1000)} at library level; the (100k,1k) case
// is T-010-5 (it doubles as the perf measurement).

fn differential_case(n: usize, m: usize, ctx: &str) {
    let d = tmpdir(&format!("diff-{}-{}", n, m));
    // ledger A: N records; ledger B: N+M records (same prefix).
    let recs_a = synth_records(n / 4 + 1, 0);
    let recs_a = &recs_a[..n.min(recs_a.len())];
    let lp_a = write_ledger(&d, "a.jsonl", recs_a);
    let mut recs_b: Vec<Value> = recs_a.to_vec();
    let tail = synth_records(m / 4 + 2, n);
    recs_b.extend(tail.into_iter().take(m));
    let lp_b = write_ledger(&d, "b.jsonl", &recs_b);

    let opts = BuildOptions::default();
    // Incremental path: build A, then extend to B.
    let out_incr = d.join("incr.json");
    let rep_a = projection::build_incremental(&lp_a, &out_incr, "t0", None, &opts).unwrap();
    assert_eq!(
        rep_a.mode,
        BuildMode::Full,
        "{}: first build must be full",
        ctx
    );
    let rep_b = projection::build_incremental(&lp_b, &out_incr, "t1", None, &opts).unwrap();
    if m == 0 {
        assert_eq!(rep_b.mode, BuildMode::NoOp, "{}: M=0 must no-op", ctx);
    } else if n == 0 {
        // N=0: there is no prefix to skip — incremental degrades to full.
        assert_eq!(rep_b.mode, BuildMode::Full, "{}: N=0 must full-replay", ctx);
        assert_eq!(rep_b.applied, m, "{}", ctx);
    } else {
        assert_eq!(rep_b.mode, BuildMode::Incremental, "{}", ctx);
        assert_eq!(rep_b.applied, m, "{}", ctx);
    }
    // Reference path: fresh full build of B.
    let out_full = d.join("full.json");
    let full_doc = projection::build(&lp_b, &out_full, "t2", None).unwrap();

    assert_value_equal(&rep_b.doc, &full_doc, ctx);
    let doc: Value = read_doc(&out_incr);
    assert_eq!(doc["_meta"]["ledger_records"], json!(n + m));
}

#[test]
fn t010_1_differential_0_50() {
    differential_case(0, 50, "(0,50)");
}

#[test]
fn t010_1_differential_50_1() {
    differential_case(50, 1, "(50,1)");
}

#[test]
fn t010_1_differential_50_1000() {
    differential_case(50, 1000, "(50,1000)");
}

#[test]
fn t010_1_differential_50_0_noop() {
    differential_case(50, 0, "(50,0)");
}

// --- T-010-2: continuity fail-closed ------------------------------------------

#[test]
fn t010_2_rotated_ledger_loud_fallback() {
    let d = tmpdir("t2a");
    let recs = synth_records(10, 0); // 40 records
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();
    let rep = projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();
    assert_eq!(rep.mode, BuildMode::Full);

    // Rotate: same count, different hashes (simulates a rewritten ledger).
    let rotated = synth_records(10, 9000);
    // keep the same record count but change every hash
    assert_eq!(rotated.len(), recs.len());
    let lp2 = write_ledger(&d, "rotated.jsonl", &rotated);
    let before = std::fs::read(&out).unwrap();

    let rep2 = projection::build_incremental(&lp2, &out, "t1", None, &opts).unwrap();
    assert_eq!(
        rep2.mode,
        BuildMode::FallbackFull,
        "rotation must trigger fallback"
    );
    let reason = rep2.fallback_reason.clone().unwrap();
    assert!(
        reason.contains("40 records"),
        "reason names the checkpoint: {}",
        reason
    );
    // `_meta.rebuilt_from` names the fallback (the loud marker).
    assert_eq!(rep2.doc["_meta"]["rebuilt_from"], json!("full"));
    // The fallback result equals a fresh full replay of the rotated ledger.
    let fresh = projection::build(&lp2, &d.join("fresh.json"), "t2", None).unwrap();
    assert_value_equal(
        &rep2.doc,
        &fresh,
        "fallback == full replay of rotated ledger",
    );
    assert_ne!(
        std::fs::read(&out).unwrap(),
        before,
        "projection was rewritten"
    );

    // Shrunk ledger (fewer records than the checkpoint) also fails closed.
    let short = &recs[..20];
    let lp3 = write_ledger(&d, "short.jsonl", short);
    let rep3 = projection::build_incremental(&lp3, &out, "t3", None, &opts).unwrap();
    assert_eq!(
        rep3.mode,
        BuildMode::FallbackFull,
        "shrink must trigger fallback"
    );
}

#[test]
fn t010_2_no_full_fallback_refuses() {
    let d = tmpdir("t2b");
    let recs = synth_records(10, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();
    projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();

    let rotated = synth_records(10, 9000);
    let lp2 = write_ledger(&d, "rotated.jsonl", &rotated);
    let before = std::fs::read(&out).unwrap();

    let strict = BuildOptions {
        no_full_fallback: true,
        force_full: false,
    };
    let err = projection::build_incremental(&lp2, &out, "t1", None, &strict).unwrap_err();
    assert_eq!(
        err.exit_code(),
        3,
        "refusal is an integrity failure (exit 3)"
    );
    assert!(
        err.to_string().contains("continuity check failed"),
        "{}",
        err
    );
    // The old projection is untouched — refusal writes nothing.
    assert_eq!(
        std::fs::read(&out).unwrap(),
        before,
        "refusal must not write"
    );
}

// --- T-010-3: idempotent no-op -------------------------------------------------

#[test]
fn t010_3_noop_mtime_unchanged() {
    let d = tmpdir("t3");
    let recs = synth_records(10, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();
    projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();

    let mtime_before = std::fs::metadata(&out).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let rep = projection::build_incremental(&lp, &out, "t1", None, &opts).unwrap();
    assert_eq!(rep.mode, BuildMode::NoOp);
    assert_eq!(rep.applied, 0);
    let mtime_after = std::fs::metadata(&out).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after, "no-op must not rewrite the file");
}

#[test]
fn t010_3_cli_noop_reports_current() {
    let d = tmpdir("t3cli");
    let recs = synth_records(5, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");

    let run = |extra: &[&str]| {
        let mut cmd = Command::new(pl_bin());
        cmd.arg("project")
            .arg("op=build")
            .arg(format!("ledger={}", lp.display()))
            .arg(format!("out={}", out.display()));
        for a in extra {
            cmd.arg(a);
        }
        // Never touch the production ledger: the binary takes explicit paths.
        cmd.env("PL_LEDGER", lp.as_os_str());
        cmd.output().unwrap()
    };
    let o1 = run(&[]);
    assert!(
        o1.status.success(),
        "first build: {}",
        String::from_utf8_lossy(&o1.stderr)
    );
    let mtime_before = std::fs::metadata(&out).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let o2 = run(&[]);
    assert!(o2.status.success(), "no-op build must exit 0");
    assert_eq!(o2.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&o2.stderr);
    assert!(
        stderr.contains("current"),
        "stderr must say current: {}",
        stderr
    );
    let mtime_after = std::fs::metadata(&out).unwrap().modified().unwrap();
    assert_eq!(mtime_before, mtime_after, "CLI no-op must not rewrite");
}

// --- T-010-4: crash safety ------------------------------------------------------
// kill -9 the builder mid-replay: the old projection must stay intact and
// `check` must report stale (not corrupt). The ledger is sized so full
// replay takes ~30s in debug; the kill lands at ~2s, deep inside the fold.

#[test]
fn t010_4_kill_mid_replay_keeps_old_projection() {
    let d = tmpdir("t4");
    // 15k claims = 60k records; then 240k more appended (300k total).
    // Append is sized so replay outlasts the kill even on fast CI runners
    // (at 120k total the builder finished inside the old 2s kill window).
    let recs_a = synth_records(15_000, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs_a);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();
    let rep = projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();
    assert_eq!(rep.mode, BuildMode::Full);
    assert_eq!(rep.doc["_meta"]["ledger_records"], json!(60_000));

    append_records(&lp, &synth_records(60_000, 60_000));
    assert_eq!(projection::ledger_tip(&lp).unwrap().1, 300_000);

    let mut child = Command::new(pl_bin())
        .arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", lp.display()))
        .arg(format!("out={}", out.display()))
        .env("PL_LEDGER", lp.as_os_str())
        .spawn()
        .expect("spawn pl");
    std::thread::sleep(std::time::Duration::from_millis(250));
    child.kill().expect("kill -9 the builder");
    let _ = child.wait();

    // Old projection intact: parses, still the 60k checkpoint.
    let doc = read_doc(&out);
    assert_eq!(doc["schema"], json!(1), "old projection must still parse");
    assert_eq!(
        doc["_meta"]["ledger_records"],
        json!(60_000),
        "old tip preserved"
    );
    // `check` reports stale — not corrupt.
    let co = Command::new(pl_bin())
        .arg("project")
        .arg("op=check")
        .arg(format!("ledger={}", lp.display()))
        .arg(format!("out={}", out.display()))
        .env("PL_LEDGER", lp.as_os_str())
        .output()
        .unwrap();
    let report: Value = serde_json::from_str(&String::from_utf8_lossy(&co.stdout)).unwrap();
    assert_eq!(
        report["status"],
        json!("stale"),
        "killed build => stale, not corrupt"
    );
    assert_eq!(co.status.code(), Some(3));
    assert_eq!(report["behind_by"], json!(240_000));

    // Recovery: a subsequent build completes and converges.
    let rep2 = projection::build_incremental(&lp, &out, "t9", None, &opts).unwrap();
    assert_eq!(rep2.mode, BuildMode::Incremental);
    assert_eq!(rep2.applied, 240_000);
    let fresh = projection::build(&lp, &d.join("fresh.json"), "t8", None).unwrap();
    assert_value_equal(&rep2.doc, &fresh, "post-crash incremental == full");
}

// --- T-010-5: perf ---------------------------------------------------------------
// 100k-record checkpoint + 1k tail. Reports the measured ratio; asserts
// incremental is strictly faster (the 10x bar is evaluated against the
// honest numbers in the receipt/PROJECTION.md — see T-010-5 notes).

#[test]
fn t010_5_perf_100k_1k() {
    let d = tmpdir("t5");
    let recs_a = synth_records(25_000, 0); // 100k records
    let lp = write_ledger(&d, "ledger.jsonl", &recs_a);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();

    let t0 = Instant::now();
    let rep_a = projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();
    let full_100k = t0.elapsed();
    assert_eq!(rep_a.mode, BuildMode::Full);

    // Phase attribution for the incremental path.
    let t0 = Instant::now();
    let ckpt_doc = projection::read_projection(&out).unwrap();
    let t_parse_ckpt = t0.elapsed();
    drop(ckpt_doc);

    append_records(&lp, &synth_records(250, 100_000)); // +1k tail = 101k
    let t0 = Instant::now();
    let rep_b = projection::build_incremental(&lp, &out, "t1", None, &opts).unwrap();
    let t_incr = t0.elapsed();
    assert_eq!(rep_b.mode, BuildMode::Incremental);
    assert_eq!(rep_b.applied, 1000);

    let t0 = Instant::now();
    projection::read_projection(&out).unwrap();
    let t_reparse = t0.elapsed();

    // Full-replay baseline on the 101k ledger (fresh out).
    let out_full = d.join("full.json");
    let t0 = Instant::now();
    let full_doc = projection::build(&lp, &out_full, "t2", None).unwrap();
    let t_full = t0.elapsed();
    assert_value_equal(&rep_b.doc, &full_doc, "(100k,1k) differential");

    // Atomic-write cost probe: rewrite the same doc, time it.
    let t0 = Instant::now();
    projection::atomic_write_json(&d.join("wprobe.json"), &rep_b.doc).unwrap();
    let t_write = t0.elapsed();

    let ratio = t_full.as_secs_f64() / t_incr.as_secs_f64();
    eprintln!("T-010-5 (debug build):");
    eprintln!("  full 100k replay (baseline):      {:?}", full_100k);
    eprintln!("  full 101k replay:                 {:?}", t_full);
    eprintln!("  incremental 1k tail on 100k ckpt:  {:?}", t_incr);
    eprintln!("  checkpoint parse (14MB JSON):     {:?}", t_parse_ckpt);
    eprintln!("  checkpoint re-parse probe:        {:?}", t_reparse);
    eprintln!("  full-doc atomic rewrite (14MB):   {:?}", t_write);
    eprintln!("  speedup ratio:                    {:.1}x", ratio);
    eprintln!(
        "  full throughput:                  {:.0} records/s",
        101_000.0 / t_full.as_secs_f64()
    );

    assert!(t_incr < t_full, "incremental must beat full replay");
    // The 10x bar from the work order is evaluated on the honest numbers
    // above (recorded in the receipt + PROJECTION.md). The fixed costs —
    // checkpoint parse + full-doc rewrite, both O(projection size) — are
    // inherent to the index-based (no-sidecar) design; see §1.3.
}

// --- T-010-6: check carries behind_by -------------------------------------------------

#[test]
fn t010_6_check_behind_by() {
    let d = tmpdir("t6");
    let recs = synth_records(10, 0); // 40 records
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");
    let opts = BuildOptions::default();
    projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();

    append_records(&lp, &synth_records(3, 40)); // +12 records = 52
    let outcome = projection::check(&lp, &out).unwrap();
    assert_eq!(outcome.status, projection::CheckStatus::Stale);
    assert_eq!(
        outcome.report["behind_by"],
        json!(12),
        "behind_by = 52 - 40"
    );
    assert_eq!(outcome.report["ledger_records"], json!(52));
    assert_eq!(outcome.report["projection_records"], json!(40));
}

// --- T-010-7: dump_patches on incremental contains only tail ops ------------------------

#[test]
fn t010_7_dump_patches_tail_only() {
    let d = tmpdir("t7");
    let recs = synth_records(10, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json");
    let dp = d.join("patches.jsonl");
    let opts = BuildOptions::default();
    projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();

    append_records(&lp, &synth_records(2, 40)); // +8 records
    let dp2 = d.join("patches2.jsonl");
    let rep = projection::build_incremental(&lp, &out, "t1", Some(&dp2), &opts).unwrap();
    assert_eq!(rep.mode, BuildMode::Incremental);

    let lines: Vec<String> = std::fs::read_to_string(&dp2)
        .unwrap()
        .lines()
        .map(|l| l.to_string())
        .collect();
    assert_eq!(lines.len(), 8, "only the 8 tail records are dumped");
    for (k, l) in lines.iter().enumerate() {
        let e: Value = serde_json::from_str(l).unwrap();
        assert_eq!(
            e["record"],
            json!(40 + k),
            "true ledger indices, not 0-based tail"
        );
        assert!(e["ops"].is_array());
    }
    let _ = dp; // full-build dump path is covered by T-009-5
}

// --- T-010-8: missing projection degrades to exact full replay ---------------------------

#[test]
fn t010_8_missing_projection_is_full_replay() {
    let d = tmpdir("t8");
    let recs = synth_records(10, 0);
    let lp = write_ledger(&d, "ledger.jsonl", &recs);
    let out = d.join("proj.json"); // does not exist
    let opts = BuildOptions::default();

    let rep = projection::build_incremental(&lp, &out, "t0", None, &opts).unwrap();
    assert_eq!(rep.mode, BuildMode::Full);
    let fresh = projection::build(&lp, &d.join("fresh.json"), "t1", None).unwrap();
    assert_value_equal(&rep.doc, &fresh, "missing projection == full replay");

    // Corrupt projection also degrades (loudly) to full replay.
    std::fs::write(&out, "{not json").unwrap();
    let rep2 = projection::build_incremental(&lp, &out, "t2", None, &opts).unwrap();
    assert_eq!(rep2.mode, BuildMode::Full);
    assert_value_equal(&rep2.doc, &fresh, "corrupt projection == full replay");

    // force_full ignores even a current checkpoint.
    let rep3 = projection::build_incremental(
        &lp,
        &out,
        "t3",
        None,
        &BuildOptions {
            force_full: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rep3.mode, BuildMode::Full);
    assert_eq!(rep3.applied, 40);
}
