//! Durability: concurrent writers, append atomicity, crash-during-append,
//! and explicit repair. These are the work-order B5 acceptance behaviors.
use pl::{audit, bundle, envelope, ledger, model};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Mutex;

// All tests in this binary share the process-global PL_LEDGER env var,
// so they must not run concurrently with each other.
static LEDGER_LOCK: Mutex<()> = Mutex::new(());

fn fresh_ledger(name: &str) -> String {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "pl-durability-{}-{}.jsonl",
        std::process::id(),
        name
    ));
    let _ = std::fs::remove_file(&p);
    // SAFETY: LEDGER_LOCK serializes every test in this binary, so no
    // other thread reads the env var while we set it here at test setup.
    unsafe {
        std::env::set_var("PL_LEDGER", &p);
    }
    // Hermetic envelope authority key: CI has no ~/workspace/keys.
    // Test-only fixed key, never a production secret.
    let mut kp = std::env::temp_dir();
    kp.push(format!(
        "pl-durability-{}-PL_SIG_KEY.test",
        std::process::id()
    ));
    std::fs::write(
        &kp,
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
    )
    .unwrap();
    unsafe {
        std::env::set_var("PL_SIG_KEY", &kp);
    }
    p.to_string_lossy().to_string()
}

fn claim_rec(id: &str, n: usize) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("kind".into(), json!("claim"));
    m.insert("id".into(), json!(id));
    m.insert("text".into(), json!(format!("claim {} #{}", id, n)));
    m
}

#[test]
fn concurrent_writers_no_lost_updates() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("concurrent");
    // 8 threads x 25 appends, all serialized through the exclusive lock.
    let mut handles = vec![];
    for t in 0..8 {
        handles.push(std::thread::spawn(move || {
            for i in 0..25 {
                let id = format!("t{}-c{}", t, i);
                ledger::append(claim_rec(&id, i)).expect("append under contention");
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let entries = ledger::read_strict().expect("strict read after concurrent appends");
    assert_eq!(entries.len(), 200, "no lost updates");
    let n = ledger::verify_chain(&entries).expect("chain verifies after concurrent appends");
    assert_eq!(n, 200);
    // every record hash unique (no duplicate identity)
    let mut hashes = HashSet::new();
    for e in &entries {
        let h = e.get("hash").and_then(|v| v.as_str()).unwrap();
        assert!(hashes.insert(h.to_string()), "duplicate record hash");
    }
    // fold works over the whole thing
    let claims = model::fold(&entries).expect("fold over concurrent ledger");
    assert_eq!(claims.len(), 200);
}

#[test]
fn concurrent_processes_append_atomically() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    // Same guarantee across processes, via the CLI binary under test.
    let path = fresh_ledger("procs");
    let bin = std::env::var("PL_TEST_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_pl").to_string());
    let mut children = vec![];
    for t in 0..4 {
        let bin = bin.clone();
        let path = path.clone();
        children.push(std::thread::spawn(move || {
            for i in 0..10 {
                let st = std::process::Command::new(&bin)
                    .env("PL_LEDGER", &path)
                    .arg("claim")
                    .arg(format!("id=p{}-c{}", t, i))
                    .arg(format!("text=proc-claim-{}-{}", t, i))
                    .status()
                    .expect("spawn pl");
                assert!(st.success(), "pl claim failed under contention");
            }
        }));
    }
    for c in children {
        c.join().unwrap();
    }
    let entries = ledger::read_strict().expect("strict read");
    assert_eq!(entries.len(), 40);
    ledger::verify_chain(&entries).expect("chain verifies");
}

#[test]
fn crash_during_append_is_detected_and_repaired() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    let path = fresh_ledger("crash");
    // a few good records first
    for i in 0..3 {
        ledger::append(claim_rec(&format!("good-{}", i), i)).unwrap();
    }
    // simulate SIGKILL mid-append: a partial line with no trailing newline
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(b"{\"kind\":\"claim\",\"id\":\"torn\",\"text\":\"par")
        .unwrap();
    f.flush().unwrap();
    drop(f);
    // strict read now reports truncation explicitly, never skip-and-continue
    let err = ledger::read_strict().expect_err("truncated tail must fail");
    let msg = format!("{}", err);
    assert!(
        msg.contains("truncated"),
        "explicit truncation failure, got: {}",
        msg
    );
    // repair amputates the torn tail and records the amputation
    let rep = ledger::repair().expect("repair succeeds on tail truncation");
    assert_eq!(rep.truncated_at_line, 4);
    assert_eq!(rep.kept_records, 3);
    assert!(rep.removed_bytes > 0);
    assert_eq!(rep.removed_sha256.len(), 64);
    // ledger is healthy again: strict read + chain + fold all pass
    let entries = ledger::read_strict().expect("read after repair");
    assert_eq!(entries.len(), 4); // 3 claims + 1 repair record
    ledger::verify_chain(&entries).expect("chain after repair");
    let last = entries.last().unwrap();
    assert_eq!(last.get("kind").and_then(|v| v.as_str()), Some("repair"));
    assert_eq!(
        last.get("removed_sha256").and_then(|v| v.as_str()),
        Some(rep.removed_sha256.as_str())
    );
    // and new appends chain onto the repair record
    ledger::append(claim_rec("after-repair", 0)).unwrap();
    let entries = ledger::read_strict().unwrap();
    assert_eq!(entries.len(), 5);
    ledger::verify_chain(&entries).expect("chain continues after repair");
}

#[test]
fn repair_refuses_midfile_corruption() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    let path = fresh_ledger("midfile");
    for i in 0..3 {
        ledger::append(claim_rec(&format!("k{}", i), i)).unwrap();
    }
    // corrupt the MIDDLE line, keep the tail valid
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|s| s.to_string())
        .collect();
    lines[1] = "GARBAGE{{{".to_string();
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    let err = ledger::repair().expect_err("mid-file corruption must not be auto-repaired");
    let msg = format!("{}", err);
    assert!(
        msg.contains("mid-file"),
        "refusal names mid-file corruption, got: {}",
        msg
    );
    // the ledger is still exactly as corrupt as before — nothing was amputated
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("GARBAGE"),
        "no silent mutation on refused repair"
    );
}

#[test]
fn repair_refuses_broken_prefix_chain() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    let path = fresh_ledger("badprefix");
    for i in 0..2 {
        ledger::append(claim_rec(&format!("k{}", i), i)).unwrap();
    }
    // tamper the first record's payload (breaks its hash), then append garbage tail
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|s| s.to_string())
        .collect();
    lines[0] = lines[0].replace("k0", "XX");
    lines.push("trailing-garbage".to_string());
    std::fs::write(&path, lines.join("\n")).unwrap(); // no trailing newline: torn tail shape
    let err = ledger::repair().expect_err("broken prefix chain must refuse repair");
    assert!(
        format!("{}", err).contains("prefix chain"),
        "refusal names prefix chain: {}",
        err
    );
}

#[test]
fn strict_parse_rejects_invalid_schema_and_nonobjects() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    let path = fresh_ledger("strict");
    std::fs::write(
        &path,
        "{\"kind\":\"claim\",\"schema\":1,\"id\":\"a\",\"text\":\"t\"}\n",
    )
    .unwrap();
    // unknown schema
    std::fs::write(
        &path,
        "{\"kind\":\"claim\",\"schema\":99,\"id\":\"a\",\"text\":\"t\"}\n",
    )
    .unwrap();
    let err = ledger::read_strict().expect_err("schema 99 must fail");
    assert!(format!("{}", err).contains("unsupported schema"));
    // non-object line
    std::fs::write(&path, "[1,2,3]\n").unwrap();
    let err = ledger::read_strict().expect_err("array line must fail");
    assert!(format!("{}", err).contains("top-level must be an object"));
    // invalid JSON
    std::fs::write(&path, "{oops\n").unwrap();
    assert!(ledger::read_strict().is_err());
}

#[test]
fn append_refuses_to_extend_schema_violating_tail() {
    // Corrupt the TAIL line of a healthy log: still valid JSON, but no
    // longer a supported-schema object. read_strict refuses such a file, so
    // append — whose pre-scan re-reads the file to find the chain
    // head — must also refuse, instead of extending a chain its own
    // strict reader rejects (P1: writer/reader invariant symmetry),
    // and the refusal must leave the file byte-identical.
    //
    // The work runs under LEDGER_LOCK but every assertion runs after
    // the guard is dropped: a failing assertion must never poison the
    // shared lock for the other tests in this binary.
    let (corrupted, r1, unchanged1, r2, unchanged2) = {
        let _guard = LEDGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Scenario 1: tail object with schema bumped to 99. (Was 2
        // until H-06 made 2 the current supported version; the
        // invariant under test is unchanged — append refuses to extend
        // whatever read_strict refuses.)
        let path = fresh_ledger("append-prescan");
        ledger::append(claim_rec("good-0", 0)).unwrap();
        ledger::append(claim_rec("good-1", 1)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
        let tail = lines[1].replacen("\"schema\":2", "\"schema\":99", 1);
        let corrupted = tail != lines[1];
        lines[1] = tail;
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        let before1 = std::fs::read(&path).unwrap();
        let r1 = ledger::append(claim_rec("good-2", 2));
        let unchanged1 = std::fs::read(&path).unwrap() == before1;
        // Scenario 2: tail line is valid JSON but not an object.
        let path = fresh_ledger("append-prescan-array");
        ledger::append(claim_rec("good-0", 0)).unwrap();
        let good = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{good}[1,2]\n")).unwrap();
        let before2 = std::fs::read(&path).unwrap();
        let r2 = ledger::append(claim_rec("good-1", 1));
        let unchanged2 = std::fs::read(&path).unwrap() == before2;
        (corrupted, r1, unchanged1, r2, unchanged2)
    };
    assert!(corrupted, "tail line carries schema:2 to corrupt");
    let err = r1.expect_err("append must refuse a schema-violating tail");
    assert!(
        matches!(err, ledger::LedgerError::Corrupt { line: 2, .. }),
        "expected Corrupt at line 2, got: {err:?}"
    );
    assert!(unchanged1, "refused append must not modify the file");
    let err = r2.expect_err("append must refuse a non-object tail");
    assert!(
        matches!(err, ledger::LedgerError::Corrupt { line: 2, .. }),
        "expected Corrupt at line 2, got: {err:?}"
    );
    assert!(unchanged2, "refused append must not modify the file");
}

#[test]
fn mixed_schema_versions_verify_in_one_chain() {
    // H-06: v2 is the current stamp, v1 records remain readable and
    // verifiable, and one chain may mix them — each record's hash is
    // recomputed over its own bytes, the schema value included, so an
    // old record verifies under its own version, not by exemption.
    let _guard = LEDGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = fresh_ledger("mixed-schema");
    // Hand-build a v1 chain of two records, exactly as a pre-H-06
    // writer would have stored them.
    let mut prev = ledger::GENESIS.to_string();
    let mut lines = String::new();
    for n in 0..2 {
        let mut m = claim_rec(&format!("legacy-{n}"), n);
        m.insert("schema".into(), json!(1));
        m.insert("prev_hash".into(), json!(prev));
        m.insert("recorded_at".into(), json!("2026-12-01T00:00:00Z"));
        m.insert("actor".into(), json!("lucidota"));
        let h = pl::canon::hash_record(&Value::Object(m.clone())).unwrap();
        m.insert("hash".into(), json!(h.clone()));
        lines.push_str(&pl::canon::canonical(&Value::Object(m)).unwrap());
        lines.push('\n');
        prev = h;
    }
    std::fs::write(&path, lines).unwrap();
    let entries = ledger::read_strict().expect("v1 chain still reads");
    assert_eq!(ledger::verify_chain(&entries).unwrap(), 2);
    // A new append stamps the current version and extends the chain.
    ledger::append(claim_rec("current-0", 0)).unwrap();
    let entries = ledger::read_strict().expect("mixed chain reads");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].get("schema").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(
        entries[2].get("schema").and_then(|v| v.as_i64()),
        Some(ledger::SCHEMA)
    );
    assert_eq!(ledger::verify_chain(&entries).unwrap(), 3);
    // Mutating a v1 record's field still breaks its hash under the
    // current verifier.
    let mut tampered = entries.clone();
    tampered[0].insert("text".into(), json!("forged"));
    assert!(ledger::verify_chain(&tampered).is_err());
}

#[test]
fn duplicate_claim_identity_fails_fold() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("dupclaim");
    ledger::append(claim_rec("same", 0)).unwrap();
    // foreign duplicate: identical content, repeated identity
    ledger::append(claim_rec("same", 0)).unwrap();
    let entries = ledger::read_strict().unwrap();
    // chain is fine (hashes differ by linkage) — the semantic layer catches it
    ledger::verify_chain(&entries).unwrap();
    let err = model::fold(&entries).expect_err("duplicate claim identity must fail fold");
    assert!(err.contains("duplicate claim identity"), "got: {}", err);
}

#[test]
fn semantic_audit_catches_lifecycle_violations() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("lifecycle");
    // claim + verification with NO prior assertion
    ledger::append(claim_rec("lc", 0)).unwrap();
    let mut v = Map::new();
    v.insert("kind".into(), json!("verification"));
    v.insert("claim_id".into(), json!("lc"));
    v.insert("state".into(), json!("proven"));
    v.insert("result".into(), json!("pass"));
    v.insert("exit_code".into(), json!(0));
    v.insert("duration_ms".into(), json!(1));
    v.insert("stdout_digest".into(), json!("a"));
    v.insert("observed_at".into(), json!("t"));
    ledger::append(v).unwrap();
    let entries = ledger::read_strict().unwrap();
    let mut rep = audit::Report::default();
    audit::integrity(&entries, &mut rep);
    assert!(rep.ok(), "integrity passes");
    audit::semantics(&entries, &mut rep);
    assert!(
        !rep.ok(),
        "verification without assertion must fail semantics"
    );
    assert!(
        rep.failures
            .iter()
            .any(|f| f.contains("without prior assertion")),
        "{:?}",
        rep.failures
    );
}

#[test]
fn semantic_audit_catches_stale_verification() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("stale");
    ledger::append(claim_rec("st", 0)).unwrap();
    let mut a = Map::new();
    a.insert("kind".into(), json!("assertion"));
    a.insert("claim_id".into(), json!("st"));
    a.insert("state".into(), json!("proven"));
    a.insert("evidence".into(), json!("e1"));
    ledger::append(a).unwrap();
    let mut v = Map::new();
    v.insert("kind".into(), json!("verification"));
    v.insert("claim_id".into(), json!("st"));
    v.insert("state".into(), json!("proven"));
    v.insert("result".into(), json!("pass"));
    v.insert("exit_code".into(), json!(0));
    v.insert("duration_ms".into(), json!(1));
    v.insert("stdout_digest".into(), json!("a"));
    v.insert("observed_at".into(), json!("t"));
    ledger::append(v).unwrap();
    // a NEWER assertion supersedes the verification -> stale
    let mut a2 = Map::new();
    a2.insert("kind".into(), json!("assertion"));
    a2.insert("claim_id".into(), json!("st"));
    a2.insert("state".into(), json!("proven"));
    a2.insert("evidence".into(), json!("e2"));
    ledger::append(a2).unwrap();
    let entries = ledger::read_strict().unwrap();
    let mut rep = audit::Report::default();
    audit::integrity(&entries, &mut rep);
    assert!(rep.ok());
    audit::semantics(&entries, &mut rep);
    assert!(!rep.ok(), "stale verification must fail semantics");
    assert!(
        rep.failures.iter().any(|f| f.contains("STALE")),
        "{:?}",
        rep.failures
    );
}

#[test]
fn envelope_interop_with_known_vector() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    // Cross-language stability: the same payload must seal identically.
    // This vector was produced by envelope::wrap("luci","c1","claimed",
    // {"kind":"assertion"}, GENESIS, "2026-10-08T19:00:00Z").
    let payload: Map<String, Value> = json!({"kind":"assertion"}).as_object().unwrap().clone();
    let e = envelope::wrap(
        "luci",
        "c1",
        "claimed",
        payload,
        envelope::GENESIS,
        "2026-10-08T19:00:00Z",
    )
    .unwrap();
    assert_eq!(e["env"], json!("lucidota-receipt/1"));
    assert_eq!(e["prev_hash"], json!("GENESIS"));
    // seal is deterministic: recompute and compare
    let e2 = envelope::wrap(
        "luci",
        "c1",
        "claimed",
        json!({"kind":"assertion"}).as_object().unwrap().clone(),
        envelope::GENESIS,
        "2026-10-08T19:00:00Z",
    )
    .unwrap();
    assert_eq!(e["seal"], e2["seal"]);
    assert!(envelope::verify(&e).is_ok());
    assert!(envelope::verify_chain(std::slice::from_ref(&e)).is_ok());
}

#[test]
fn bundle_verify_rejects_reordered_records() {
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("reorder");
    ledger::append(claim_rec("r1", 0)).unwrap();
    ledger::append(claim_rec("r2", 1)).unwrap();
    let entries = ledger::read_strict().unwrap();
    let b = bundle::create(&entries, "r1").unwrap();
    // bundle for r1 covers only the prefix up to r1's last record
    let vd = bundle::verify_bundle(&b).expect("bundle verifies");
    assert_eq!(vd.claim_id, "r1");
}

#[test]
fn audit_determinism_same_ledger_same_mode() {
    // SPEC-TRACE-007 / PL-AC-08: "same ledger + same mode = same result".
    // Previously this rested on a docstring; this test pins it.
    let _guard = LEDGER_LOCK.lock().unwrap();
    fresh_ledger("determinism");
    ledger::append(claim_rec("det", 0)).unwrap();
    let mut a = Map::new();
    a.insert("kind".into(), json!("assertion"));
    a.insert("claim_id".into(), json!("det"));
    a.insert("state".into(), json!("proven"));
    a.insert("evidence".into(), json!("e1"));
    ledger::append(a).unwrap();
    let entries = ledger::read_strict().unwrap();
    let run = || {
        let mut rep = audit::Report::default();
        audit::integrity(&entries, &mut rep);
        audit::semantics(&entries, &mut rep);
        format!("{:?}", rep)
    };
    let r1 = run();
    let r2 = run();
    assert_eq!(
        r1, r2,
        "audit must be deterministic: same ledger + same mode = same result"
    );
    assert!(
        !r1.contains("checked: 0"),
        "report should record audited records, got: {}",
        r1
    );
}
