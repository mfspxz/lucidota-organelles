//! Integration tests for `pl project` (SPEC-GAP-PL-009).
//! T-009-1..T-009-5 per the pl-009 work order. Differential tests drive the
//! Python reference (`tests/fixtures/projection.py`, vendored 2026-12-23
//! from proof-ledger/projection.py) via subprocess and compare at the
//! `serde_json::Value` level after normalizing `_meta.builder`/`built_at`.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn crate_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn py_projection() -> PathBuf {
    crate_dir().join("tests/fixtures/projection.py")
}

fn pl_bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_pl")).to_path_buf()
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pl-proj-test-{}-{}", tag, std::process::id()));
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

fn py_build(ledger: &Path, out: &Path) {
    let st = Command::new("python3")
        .arg(py_projection())
        .arg("build")
        .arg("--ledger")
        .arg(ledger)
        .arg("--out")
        .arg(out)
        .output()
        .expect("failed to run python3");
    assert!(
        st.status.success(),
        "python build failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );
}

/// Value equality modulo the builder identity and build timestamp:
/// `_meta.builder` MUST differ ("pl project vX" vs "projection.py v1")
/// and `_meta.built_at` is time. Everything else must be Value-identical.
fn normalize(mut v: Value) -> Value {
    if let Some(meta) = v.get_mut("_meta").and_then(|m| m.as_object_mut()) {
        meta.remove("builder");
        meta.remove("built_at");
    }
    v
}

fn assert_value_equal(py_doc: &Value, rs_doc: &Value, ctx: &str) {
    let a = normalize(py_doc.clone());
    let b = normalize(rs_doc.clone());
    assert_eq!(a, b, "differential mismatch ({})", ctx);
}

// --- T-009-1: fixture differential -------------------------------------------
// Edge cases: full lifecycle, orphan stub, unknown kind, assertion without
// claim_id, `~` and `/` in claim ids, int/float passthrough, falsy
// observed_at (Python skips ""), missing optional fields.

fn fixture_records() -> Vec<Value> {
    vec![
        json!({"kind":"claim","id":"c1","subject":"s","text":"t","actor":"a",
               "observed_at":"2026-10-08T22:00:00Z","hash":"h1"}),
        json!({"kind":"assertion","claim_id":"c1","state":"implemented",
               "evidence":"e1","observed_at":"2026-10-08T22:00:01Z","hash":"h2"}),
        json!({"kind":"assertion","claim_id":"c1","state":"deployed",
               "evidence":"e2","target":"tgt1",
               "observed_at":"2026-10-08T22:00:02Z","hash":"h3"}),
        json!({"kind":"verification","claim_id":"c1","result":"pass",
               "exit_code":0,"duration_ms":5,
               "observed_at":"2026-10-08T22:00:03Z","hash":"h4"}),
        // orphan assertion -> stub
        json!({"kind":"assertion","claim_id":"ghost","state":"proven",
               "evidence":"eg","observed_at":"2026-10-08T22:00:04Z","hash":"h5"}),
        // pointer escaping
        json!({"kind":"claim","id":"a/b~c","observed_at":"2026-10-08T22:00:05Z",
               "hash":"h6"}),
        // unknown kind derives nothing
        json!({"kind":"weird","id":"w1","hash":"h7"}),
        // assertion without claim_id derives nothing
        json!({"kind":"assertion","state":"proven","evidence":"ex","hash":"h8"}),
        // float/int passthrough + falsy observed_at ("") is skipped
        json!({"kind":"verification","claim_id":"c1","result":"pass",
               "exit_code":1,"duration_ms":5.5,"observed_at":"",
               "hash":"h9"}),
        // second assertion on the stub (counters on a stub view)
        json!({"kind":"assertion","claim_id":"ghost","state":"implemented",
               "evidence":"eg2","target":"tgt-g",
               "observed_at":"2026-10-08T22:00:06Z","hash":"h10"}),
        // tilde-heavy id exercising ~0 ordering
        json!({"kind":"claim","id":"~1x","hash":"h11"}),
    ]
}

#[test]
fn t009_1_fixture_differential() {
    let d = tmpdir("t1");
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let py_out = d.join("py.json");
    let rs_out = d.join("rs.json");
    py_build(&lp, &py_out);

    let st = Command::new(pl_bin())
        .arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", lp.display()))
        .arg(format!("out={}", rs_out.display()))
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "pl project build failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );

    let py_doc: Value = serde_json::from_str(&std::fs::read_to_string(&py_out).unwrap()).unwrap();
    let rs_doc: Value = serde_json::from_str(&std::fs::read_to_string(&rs_out).unwrap()).unwrap();
    // builder identity MUST differ
    assert_ne!(py_doc["_meta"]["builder"], rs_doc["_meta"]["builder"]);
    assert!(
        rs_doc["_meta"]["builder"]
            .as_str()
            .unwrap()
            .starts_with("pl project v")
    );
    assert_value_equal(&py_doc, &rs_doc, "fixture");

    // spot-check the interesting derived state
    assert_eq!(rs_doc["claims"]["c1"]["assertions"], json!(2));
    assert_eq!(rs_doc["claims"]["c1"]["verifications"], json!(2));
    assert_eq!(
        rs_doc["claims"]["c1"]["last_verification"]["duration_ms"],
        json!(5.5)
    );
    // falsy observed_at ("") must NOT have overwritten last_observed_at
    assert_eq!(
        rs_doc["claims"]["c1"]["last_observed_at"],
        json!("2026-10-08T22:00:03Z")
    );
    assert_eq!(rs_doc["claims"]["ghost"]["stub"], json!(true));
    assert_eq!(rs_doc["claims"]["ghost"]["assertions"], json!(2));
    assert!(rs_doc["claims"].get("a/b~c").is_some());
    assert!(rs_doc["claims"].get("~1x").is_some());
    assert!(rs_doc["claims"].get("w1").is_none());
    assert_eq!(rs_doc["_meta"]["ledger_hash"], json!("h11"));
    assert_eq!(rs_doc["_meta"]["ledger_records"], json!(11));
}

// --- T-009-2: real-ledger differential ---------------------------------------

#[test]
fn t009_2_real_ledger_differential() {
    let real = crate_dir().join("tests/fixtures/ledger.jsonl");
    assert!(real.exists(), "tests/fixtures/ledger.jsonl missing");
    let d = tmpdir("t2");
    let py_out = d.join("py.json");
    let rs_out = d.join("rs.json");
    py_build(&real, &py_out);
    let st = Command::new(pl_bin())
        .arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", real.display()))
        .arg(format!("out={}", rs_out.display()))
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "pl project build failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );
    let py_doc: Value = serde_json::from_str(&std::fs::read_to_string(&py_out).unwrap()).unwrap();
    let rs_doc: Value = serde_json::from_str(&std::fs::read_to_string(&rs_out).unwrap()).unwrap();
    assert_value_equal(&py_doc, &rs_doc, "real ledger");
    // Vendored snapshot of proof-ledger/ledger.jsonl (2026-12-23 import);
    // pin the count against the Python reference build, not a magic number.
    let n_claims = py_doc["claims"].as_object().unwrap().len();
    assert_eq!(rs_doc["claims"].as_object().unwrap().len(), n_claims);

    // Campaign-ledger stress: different record schema (no `kind`, no
    // `hash` on the tail record), so both implementations must agree on the
    // fold. Driven through the Python *library* entry point, not the CLI
    // (historical note: projection.py's CLI print used to do
    // `doc['_meta']['ledger_hash'][:12]`, which TypeErrored on hashless
    // tails — fixed wave-38 to print an empty tip like the Rust port).
    // Skipped honestly when the campaign ledger is absent.
    let campaign = Path::new(env!("HOME")).join("ledger/ledger-0001.jsonl");
    if campaign.exists() {
        let py_c = d.join("pyc.json");
        let rs_c = d.join("rsc.json");
        let script = format!(
            "import sys; sys.path.insert(0, r'{}'); import projection as P; \
             P.build(sys.argv[1], sys.argv[2], now='py-campaign')",
            py_projection().parent().unwrap().display()
        );
        let st = Command::new("python3")
            .arg("-c")
            .arg(&script)
            .arg(&campaign)
            .arg(&py_c)
            .output()
            .expect("failed to run python3");
        assert!(
            st.status.success(),
            "python P.build failed: {}",
            String::from_utf8_lossy(&st.stderr)
        );
        let st = Command::new(pl_bin())
            .arg("project")
            .arg("op=build")
            .arg(format!("ledger={}", campaign.display()))
            .arg(format!("out={}", rs_c.display()))
            .output()
            .unwrap();
        assert!(st.status.success());
        let py_doc: Value = serde_json::from_str(&std::fs::read_to_string(&py_c).unwrap()).unwrap();
        let rs_doc: Value = serde_json::from_str(&std::fs::read_to_string(&rs_c).unwrap()).unwrap();
        assert_value_equal(&py_doc, &rs_doc, "campaign ledger stress");
        // RIGOR R-7 (2026-10-10): the old `assert_eq!(claims.len(), 0)`
        // pinned a magic count against a LIVE external ledger
        // (~/ledger/ledger-0001.jsonl, which other lanes append claims
        // to). It was change-detection masquerading as a property and
        // went stale the moment the ledger gained claims. The
        // py-vs-rs differential above is the load-bearing check; the
        // count assertion is deleted, not updated, so no future edit
        // can "fix" it by re-pinning whatever the ledger happens to
        // hold.
    } else {
        eprintln!("SKIP campaign-ledger stress: ~/ledger/ledger-0001.jsonl absent");
    }
}

// --- T-009-3: concurrency proof ----------------------------------------------

#[test]
fn t009_3_no_torn_reads() {
    use pl::projection;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let d = tmpdir("t3");
    let real = crate_dir().join("tests/fixtures/ledger.jsonl");
    let lp = d.join("ledger.jsonl");
    std::fs::copy(&real, &lp).unwrap();
    let op = d.join("projection.json");
    let (tip_hash, _) = projection::ledger_tip(&lp).unwrap();

    // seed one complete build so readers never race a missing file
    projection::build(&lp, &op, "seed-build", None).unwrap();
    // Derive the expected claim
    // count from the seed build instead of hardcoding it.
    let n_claims = projection::read_projection(&op)
        .unwrap()
        .get("claims")
        .and_then(|c| c.as_object())
        .map(|c| c.len())
        .unwrap();

    let bad = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(AtomicUsize::new(0));
    let lp_a = Arc::new(lp);
    let op_a = Arc::new(op);
    let n_claims_a = Arc::new(n_claims);

    // 4 writers x 30 builds (same scale as the Python proof)
    let writers: Vec<_> = (0..4)
        .map(|wid| {
            let (lp, op) = (Arc::clone(&lp_a), Arc::clone(&op_a));
            std::thread::spawn(move || {
                for i in 0..30 {
                    projection::build(&lp, &op, &format!("writer-{}-build-{}", wid, i), None)
                        .unwrap();
                }
            })
        })
        .collect();

    // 4 readers x 150 lock-free reads
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (op, bad, seen) = (Arc::clone(&op_a), Arc::clone(&bad), Arc::clone(&seen));
            let tip = tip_hash.clone();
            let n_claims = Arc::clone(&n_claims_a);
            std::thread::spawn(move || {
                for _ in 0..150 {
                    match projection::read_projection(&op) {
                        Ok(doc) => {
                            let ok = doc.get("schema").and_then(|v| v.as_u64()) == Some(1)
                                && doc
                                    .get("_meta")
                                    .and_then(|m| m.get("ledger_hash"))
                                    .and_then(|v| v.as_str())
                                    == tip.as_deref()
                                && doc
                                    .get("claims")
                                    .and_then(|c| c.as_object())
                                    .map(|c| c.len())
                                    == Some(*n_claims);
                            if ok {
                                seen.fetch_add(1, Ordering::Relaxed);
                            } else {
                                bad.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Err(_) => {
                            bad.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            })
        })
        .collect();

    for w in writers {
        w.join().unwrap();
    }
    for r in readers {
        r.join().unwrap();
    }
    assert_eq!(
        bad.load(Ordering::Relaxed),
        0,
        "torn/inconsistent reads observed"
    );
    assert!(seen.load(Ordering::Relaxed) > 0);
}

// --- T-009-4: exit-code + JSON-report matrix ----------------------------------

fn run_check(ledger: &Path, out: &Path) -> (i32, Value) {
    let o = Command::new(pl_bin())
        .arg("project")
        .arg("op=check")
        .arg(format!("ledger={}", ledger.display()))
        .arg(format!("out={}", out.display()))
        .output()
        .unwrap();
    let code = o.status.code().unwrap_or(-1);
    let report: Value = serde_json::from_str(&String::from_utf8_lossy(&o.stdout))
        .expect("check must print a JSON report");
    (code, report)
}

#[test]
fn t009_4_check_exit_code_matrix() {
    let d = tmpdir("t4");
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let op = d.join("projection.json");

    // missing -> 3
    let (code, rep) = run_check(&lp, &op);
    assert_eq!(code, 3, "missing projection");
    assert_eq!(rep["status"], json!("missing"));
    assert!(rep.get("projection").is_some());

    // build, then current -> 0
    let st = Command::new(pl_bin())
        .arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", lp.display()))
        .arg(format!("out={}", op.display()))
        .output()
        .unwrap();
    assert!(st.status.success());
    let (code, rep) = run_check(&lp, &op);
    assert_eq!(code, 0, "current projection");
    assert_eq!(rep["status"], json!("current"));
    assert_eq!(rep["ledger_records"], json!(11));
    assert_eq!(rep["projection_records"], json!(11));
    assert!(rep.get("ledger_hash").is_some());

    // append a record to a copy -> stale -> 3 (JSON body distinguishes
    // stale from missing/corrupt)
    let lp2 = write_ledger(&d, "ledger2.jsonl", &fixture_records());
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&lp2).unwrap();
        writeln!(
            f,
            "{}",
            serde_json::to_string(&json!({"kind":"claim","id":"c2","hash":"h12"})).unwrap()
        )
        .unwrap();
    }
    // lp (unchanged) is still current; lp2 (one record ahead) is stale
    let (code, _) = run_check(&lp, &op);
    assert_eq!(code, 0, "unchanged ledger still current");
    let (code, rep) = run_check(&lp2, &op);
    assert_eq!(code, 3, "stale projection");
    assert_eq!(rep["status"], json!("stale"));
    assert_eq!(rep["ledger_hash"], json!("h12"));
    assert_eq!(rep["projection_hash"], json!("h11"));
    assert_eq!(rep["ledger_records"], json!(12));
    assert_eq!(rep["projection_records"], json!(11));

    // corrupt -> 3
    std::fs::write(&op, "{not json").unwrap();
    let (code, rep) = run_check(&lp, &op);
    assert_eq!(code, 3, "corrupt projection");
    assert_eq!(rep["status"], json!("corrupt"));
    assert!(rep.get("error").is_some());

    // schema mismatch -> 4
    std::fs::write(
        &op,
        serde_json::to_string(&json!({"schema": 999, "claims": {}, "_meta": {}})).unwrap(),
    )
    .unwrap();
    let (code, rep) = run_check(&lp, &op);
    assert_eq!(code, 4, "schema mismatch");
    assert_eq!(rep["status"], json!("schema_mismatch"));

    // usage: unknown op -> 2
    let o = Command::new(pl_bin())
        .arg("project")
        .arg("op=bogus")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

// --- T-009-5: error paths -----------------------------------------------------

#[test]
fn t009_5_error_paths() {
    use pl::projection;

    let d = tmpdir("t5");
    // bad JSONL line -> hard error naming file + line, no partial output
    let bad = d.join("bad.jsonl");
    std::fs::write(&bad, "{\"kind\":\"claim\",\"id\":\"c1\"}\n{nope}\n").unwrap();
    let out = d.join("out.json");
    let err = projection::build(&bad, &out, "t", None).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("bad.jsonl"), "names the file: {}", msg);
    assert!(msg.contains("line 2"), "names the line: {}", msg);
    assert_eq!(err.exit_code(), 3);
    assert!(!out.exists(), "no partial output file");

    // missing ledger -> exit 3 via CLI
    let o = Command::new(pl_bin())
        .arg("project")
        .arg("op=build")
        .arg(format!("ledger={}", d.join("nope.jsonl").display()))
        .arg(format!("out={}", out.display()))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(3));
    assert!(!out.exists());

    // non-object record line -> hard error
    let bad2 = d.join("bad2.jsonl");
    std::fs::write(&bad2, "[1,2]\n").unwrap();
    let err = projection::read_ledger(&bad2).unwrap_err();
    assert!(err.to_string().contains("top-level must be an object"));

    // claim without id -> per-record isolation (parity with projection.py's
    // proven fix: one malformed record must not kill the replay). The build
    // SUCCEEDS; the bad record is skipped and reported in `_meta.errors`.
    let bad3 = d.join("bad3.jsonl");
    std::fs::write(&bad3, "{\"kind\":\"claim\"}\n").unwrap();
    let doc = projection::build(&bad3, &out, "t", None).unwrap();
    let errs = doc["_meta"]["errors"].as_array().unwrap();
    assert_eq!(errs.len(), 1, "malformed record reported");
    assert_eq!(errs[0]["record"], json!(0));
    assert_eq!(doc["claims"].as_object().unwrap().len(), 0);
    assert!(out.exists(), "projection still written");

    // dump_patches writes one JSON object per record
    let lp = write_ledger(&d, "ledger.jsonl", &fixture_records());
    let dp = d.join("patches.jsonl");
    projection::build(&lp, &out, "t", Some(&dp)).unwrap();
    let lines: Vec<_> = std::fs::read_to_string(&dp)
        .unwrap()
        .lines()
        .map(|l| l.to_string())
        .collect();
    assert_eq!(lines.len(), 11);
    for (i, l) in lines.iter().enumerate() {
        let e: Value = serde_json::from_str(l).unwrap();
        assert_eq!(e["record"], json!(i));
        assert!(e["ops"].is_array());
    }
}
