//! CLI-level battery for Ed25519 checkpoints (Sun Eater P4, phase 8 v2).
//!
//! The point of the v2 scheme is *independent* verification: a
//! verifier who does not trust the ledger writer, holding only a copy
//! of the ledger and the published public key, can authenticate the
//! checkpoints in a fresh process. These tests drive the real `pl`
//! binary through exactly that: checkpoints are minted with a
//! throwaway host key (hex in `PL_CHECKPOINT_KEY_HEX`, the test's own
//! key — never the operator wsig key), the ledger is copied to a
//! "verifier" directory, and `pl audit --integrity` runs there with
//! an otherwise empty environment plus `PL_CHECKPOINT_PUBKEY`.
//!
//! All ledgers live under the system temp dir; `PL_LEDGER` is always
//! pointed at a scratch path so no test can touch the production
//! ledger.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Throwaway host checkpoint seed for these tests only.
const SEED: [u8; 32] = [0x5a; 32];

fn pl_bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_pl")).to_path_buf()
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "pl-ckpt-ed-test-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn seed_hex() -> String {
    hex(&SEED)
}

fn pubkey_hex() -> String {
    use ed25519_dalek::SigningKey;
    hex(SigningKey::from_bytes(&SEED).verifying_key().as_bytes())
}

/// Run `pl` against `ledger` with all checkpoint key slots cleared,
/// then apply `extra` env pairs.
fn run(ledger: &Path, args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(pl_bin());
    cmd.args(args)
        .env_remove("PL_CKPT_KEY")
        .env_remove("PL_CHECKPOINT_KEY_HEX")
        .env_remove("PL_CHECKPOINT_PUBKEY")
        .env("PL_LEDGER", ledger);
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

/// Run `pl` in a scrubbed environment — the independent verifier:
/// only the ledger copy and the public key exist.
fn run_verifier(ledger: &Path, pubkey: Option<&str>) -> Output {
    let mut cmd = Command::new(pl_bin());
    cmd.args(["audit", "--integrity"]).env_clear();
    cmd.env("PL_LEDGER", ledger);
    if let Some(pk) = pubkey {
        cmd.env("PL_CHECKPOINT_PUBKEY", pk);
    }
    cmd.output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

/// Build a scratch ledger: one claim, one unsigned checkpoint, one
/// Ed25519-signed checkpoint. Returns the ledger path.
fn build_ledger(dir: &Path) -> PathBuf {
    let ledger = dir.join("ledger.jsonl");
    let o = run(&ledger, &["claim", "id=c1", "text=checkpoint battery"], &[]);
    assert!(o.status.success(), "claim: {}", stderr(&o));
    let o = run(&ledger, &["checkpoint"], &[]);
    assert!(o.status.success(), "unsigned checkpoint: {}", stderr(&o));
    assert!(stdout(&o).contains("(unsigned)"), "{}", stdout(&o));
    let o = run(
        &ledger,
        &["checkpoint"],
        &[("PL_CHECKPOINT_KEY_HEX", &seed_hex())],
    );
    assert!(o.status.success(), "signed checkpoint: {}", stderr(&o));
    assert!(
        stdout(&o).contains("signed Ed25519"),
        "{}",
        stdout(&o)
    );
    ledger
}

#[test]
fn unsigned_checkpoint_reported_unsigned_not_failed() {
    // A ledger whose only checkpoint is unsigned (the pre-phase-8
    // shape): the chain verifies, the checkpoint is reported
    // distinctly as UNSIGNED, nothing is claimed authenticated.
    let dir = tmpdir("unsigned");
    let ledger = dir.join("ledger.jsonl");
    let o = run(&ledger, &["claim", "id=c1", "text=unsigned only"], &[]);
    assert!(o.status.success(), "claim: {}", stderr(&o));
    let o = run(&ledger, &["checkpoint"], &[]);
    assert!(o.status.success(), "checkpoint: {}", stderr(&o));
    let o = run(&ledger, &["audit", "--integrity"], &[]);
    assert!(o.status.success(), "audit: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("UNSIGNED"), "{out}");
    assert!(out.contains("OK"), "{out}");
}

#[test]
fn independent_verification_with_pubkey_only() {
    let dir = tmpdir("writer");
    let ledger = build_ledger(&dir);
    // The verifier gets a copy of the ledger and the public key —
    // nothing else. Fresh process, scrubbed environment.
    let vdir = tmpdir("verifier");
    let copy = vdir.join("ledger-copy.jsonl");
    std::fs::copy(&ledger, &copy).unwrap();
    let pk = pubkey_hex();
    let o = run_verifier(&copy, Some(&pk));
    assert!(
        o.status.success(),
        "verifier audit: {} {}",
        stdout(&o),
        stderr(&o)
    );
    assert!(stdout(&o).contains("OK"), "{}", stdout(&o));

    // Same copy, no public key: the signed checkpoint cannot be
    // authenticated, so verification fails closed.
    let o = run_verifier(&copy, None);
    assert!(!o.status.success(), "audit without pubkey must fail");
    assert!(
        stderr(&o).contains("cannot be authenticated"),
        "{}",
        stderr(&o)
    );

    // Same copy, wrong public key: fails, naming the key mismatch.
    let wrong = hex(&[0x11u8; 32]);
    // 0x11*32 may not be a valid Ed25519 point for dalek's from_bytes
    // (it accepts any 32 bytes as a compressed point in practice);
    // either a parse failure or a key-id mismatch is a fail-closed
    // outcome — both name the checkpoint key path.
    let o = run_verifier(&copy, Some(&wrong));
    assert!(!o.status.success(), "audit with wrong pubkey must fail");
}

#[test]
fn tampered_signature_detected_by_independent_verifier() {
    let dir = tmpdir("tamper-writer");
    let ledger = build_ledger(&dir);
    let vdir = tmpdir("tamper-verifier");
    let copy = vdir.join("ledger-copy.jsonl");
    std::fs::copy(&ledger, &copy).unwrap();

    // Forge: flip one hex char of the checkpoint signature, then
    // re-stamp the record hash so the unkeyed chain still verifies
    // (the RT-SWEEP-001 move — a hash chain alone cannot catch it).
    let text = std::fs::read_to_string(&copy).unwrap();
    let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    let last = lines.len() - 1;
    let mut rec: Map<String, Value> = serde_json::from_str(&lines[last]).unwrap();
    assert_eq!(
        rec.get("kind").and_then(|v| v.as_str()),
        Some("checkpoint")
    );
    let sig = rec
        .get("signature")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();
    let mut chars: Vec<char> = sig.chars().collect();
    let n = chars.len() - 1;
    chars[n] = if chars[n] == '0' { '1' } else { '0' };
    rec.insert(
        "signature".into(),
        Value::String(chars.iter().collect()),
    );
    rec.remove("hash");
    let h = pl::canon::hash_record(&Value::Object(rec.clone())).unwrap();
    rec.insert("hash".into(), Value::String(h));
    lines[last] = pl::canon::canonical(&Value::Object(rec)).unwrap();
    std::fs::write(&copy, lines.join("\n") + "\n").unwrap();

    let pk = pubkey_hex();
    let o = run_verifier(&copy, Some(&pk));
    assert!(!o.status.success(), "tampered copy must fail audit");
    assert!(
        stderr(&o).contains("signature invalid"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn malformed_checkpoint_key_fails_closed() {
    let dir = tmpdir("badkey");
    let ledger = dir.join("ledger.jsonl");
    let o = run(&ledger, &["claim", "id=c1", "text=x"], &[]);
    assert!(o.status.success(), "claim: {}", stderr(&o));
    let before = std::fs::read_to_string(&ledger).unwrap();
    let o = run(
        &ledger,
        &["checkpoint"],
        &[("PL_CHECKPOINT_KEY_HEX", "not-hex")],
    );
    assert!(!o.status.success(), "malformed key must fail");
    // Nothing was appended: a configured-but-unusable key never
    // falls back to an unsigned checkpoint.
    let after = std::fs::read_to_string(&ledger).unwrap();
    assert_eq!(before, after);
}
