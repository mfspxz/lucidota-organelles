//! Red-team: chain rewrite, envelope forgery, parser fuzzing.
//! Spree artifact (not committed).
use pl::{canon, envelope, ledger};
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

static N: AtomicU64 = AtomicU64::new(0);

fn tmp_ledger() -> String {
    let id = N.fetch_add(1, Ordering::SeqCst);
    let p = format!("/tmp/rt-ledger-{}-{}.jsonl", std::process::id(), id);
    unsafe {
        std::env::set_var("PL_LEDGER", &p);
    }
    let _ = std::fs::remove_file(&p);
    p
}

fn rec(kind: &str, seq: i64, data: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("kind".into(), json!(kind));
    m.insert("seq".into(), json!(seq));
    m.insert("data".into(), json!(data));
    m
}

/// RT-SWEEP-001: unkeyed chain rewrite by write-capable attacker.
#[test]
fn rt_sweep_001_chain_rewriteable() {
    let path = tmp_ledger();
    for i in 0..3 {
        ledger::append(rec("test", i, &format!("honest-{}", i))).unwrap();
    }
    let entries = ledger::read_strict().unwrap();
    assert!(ledger::verify_chain(&entries).is_ok());

    let raw = std::fs::read_to_string(&path).unwrap();
    let mut prev = "GENESIS".to_string();
    let mut new_lines = Vec::new();
    for (i, line) in raw.lines().enumerate() {
        let mut m: Map<String, Value> = serde_json::from_str(line).unwrap();
        if i == 1 {
            m.insert("data".into(), json!("PWNED"));
        }
        m.insert("prev_hash".into(), Value::String(prev.clone()));
        m.remove("hash");
        let h = canon::hash_record(&Value::Object(m.clone())).unwrap();
        m.insert("hash".into(), Value::String(h.clone()));
        prev = h;
        new_lines.push(canon::canonical(&Value::Object(m)).unwrap());
    }
    std::fs::write(&path, new_lines.join("\n") + "\n").unwrap();

    let evil = ledger::read_strict().unwrap();
    assert!(
        ledger::verify_chain(&evil).is_ok(),
        "expected rewrite to verify (this is the vuln)"
    );
    assert_eq!(evil[1].get("data").and_then(|v| v.as_str()), Some("PWNED"));
    println!("RT-SWEEP-001 CONFIRMED: unkeyed history rewritten, verify_chain passes");
}

/// Envelope forgery without the authority key must fail.
#[test]
fn rt_env_forgery_without_key() {
    let key = [0x11u8; 32];
    let wrong = [0x22u8; 32];
    let mut p = Map::new();
    p.insert("claim".into(), json!("x"));
    let env = envelope::wrap_with(
        &key,
        "luci",
        "c1",
        "claimed",
        p,
        "GENESIS",
        "2026-10-09T00:00:00Z",
    )
    .unwrap();

    let mut evil = env.clone();
    let sig_input = {
        let mut m = evil.clone();
        m.remove("seal");
        m.remove("sig");
        canon::canonical(&Value::Object(m)).unwrap()
    };
    evil.insert(
        "sig".into(),
        json!(envelope::sign_bytes(&wrong, &sig_input)),
    );
    let mut no_seal = evil.clone();
    no_seal.remove("seal");
    let seal = canon::hash_record(&Value::Object(no_seal)).unwrap();
    evil.insert("seal".into(), json!(seal));

    assert!(envelope::verify_with(&key, &evil).is_err());
    println!("forgery without key: REJECTED (good)");
}

/// Fuzz the envelope verifier. Must never panic, never accept garbage.
#[test]
fn rt_fuzz_envelope_verifier() {
    let key = [0x33u8; 32];
    let mut p = Map::new();
    p.insert("k".into(), json!("v"));
    let good = envelope::wrap_with(
        &key,
        "luci",
        "c1",
        "claimed",
        p,
        "GENESIS",
        "2026-10-09T00:00:00Z",
    )
    .unwrap();

    let mut cases: Vec<Map<String, Value>> = vec![Map::new()];
    for f in [
        "env",
        "ts",
        "actor",
        "claim_id",
        "status",
        "payload",
        "payload_hash",
        "prev_hash",
        "sig",
        "seal",
    ] {
        let mut m = good.clone();
        m.remove(f);
        cases.push(m);
    }
    for (f, v) in [
        ("env", json!(1)),
        ("ts", json!(null)),
        ("actor", json!(["x"])),
        ("claim_id", json!({"a": 1})),
        ("status", json!(true)),
        ("payload", json!("not-an-object")),
        ("payload", json!([1, 2])),
        ("payload_hash", json!(123)),
        ("prev_hash", json!(null)),
        ("sig", json!(42)),
        ("seal", json!(false)),
    ] {
        let mut m = good.clone();
        m.insert(f.into(), v);
        cases.push(m);
    }
    for s in [
        "", "HS256", "HS256:", ":abc", "XX:00", "HS256:zz", "HS256:00", "hs256:00",
    ] {
        let mut m = good.clone();
        m.insert("sig".into(), json!(s));
        cases.push(m);
    }
    {
        let mut m = good.clone();
        m.insert("evil_extra".into(), json!("x"));
        cases.push(m);
    }
    {
        let mut m = good.clone();
        m.insert("actor".into(), json!("a".repeat(100_000)));
        cases.push(m);
    }
    {
        let mut deep = json!({"a": 1});
        for _ in 0..500 {
            deep = json!({"nest": deep});
        }
        let mut pm = Map::new();
        pm.insert("deep".into(), deep);
        let e = envelope::wrap_with(
            &key,
            "luci",
            "c1",
            "claimed",
            pm,
            "GENESIS",
            "2026-10-09T00:00:00Z",
        )
        .unwrap();
        assert!(
            envelope::verify_with(&key, &e).is_ok(),
            "deep nest should verify"
        );
    }

    let mut ok_count = 0;
    for (i, c) in cases.iter().enumerate() {
        let r = std::panic::catch_unwind(|| envelope::verify_with(&key, c));
        match r {
            Err(_) => panic!("PANIC on fuzz case {}", i),
            Ok(Ok(())) => {
                ok_count += 1;
                println!("fuzz case {} unexpectedly verified", i);
            }
            Ok(Err(_)) => {}
        }
    }
    assert_eq!(ok_count, 0, "fuzz: some garbage verified");
    println!("fuzz: {} cases, 0 panics, 0 false accepts", cases.len());
}

/// Key material must never appear in error strings.
#[test]
fn rt_hmac_key_not_leaked_in_errors() {
    unsafe {
        std::env::set_var("PL_SIG_KEY", "/tmp/nonexistent-key-xyz-rt");
    }
    let mut p = Map::new();
    p.insert("k".into(), json!("v"));
    let e1 = envelope::wrap("luci", "c1", "claimed", p.clone(), "GENESIS", "t");
    assert!(e1.is_err());
    let msg = e1.unwrap_err();
    assert!(
        !msg.contains("nonexistent-key"),
        "error leaks path? {:?}",
        msg
    );
    // 64-hex-char key material must not appear
    let hexruns: Vec<&str> = msg
        .split(|c: char| !c.is_ascii_hexdigit())
        .filter(|s| s.len() >= 64)
        .collect();
    assert!(
        hexruns.is_empty(),
        "possible key material in error: {:?}",
        msg
    );
    println!("key-unavailable error clean: {:?}", msg);
    unsafe {
        std::env::remove_var("PL_SIG_KEY");
    }
}
