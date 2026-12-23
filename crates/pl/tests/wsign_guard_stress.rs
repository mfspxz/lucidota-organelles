//! Process-level wsign guard stress: N concurrent `pl wsign op=sign`
//! processes appending to ONE scratch manifest must produce zero glued,
//! zero blank, zero unparseable lines.
//!
//! Fully hermetic: the signing key is a scratch 32-byte seed (never the
//! real WSIG_KEY) and the manifest is a scratch path via `$WSIG_MANIFEST`.
//! The real manifest and the real key are never touched.

use std::path::{Path, PathBuf};
use std::process::Command;

fn pl_bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_pl")).to_path_buf()
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// 32 random bytes from /dev/urandom, hex-encoded: a scratch Ed25519 seed.
fn scratch_seed_hex() -> String {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom").unwrap();
    let mut b = [0u8; 32];
    f.read_exact(&mut b).unwrap();
    hex_encode(&b)
}

#[test]
fn concurrent_pl_sign_processes_no_gluing() {
    const THREADS: usize = 8;
    const SIGNS_PER_THREAD: usize = 5;
    const TOTAL: usize = THREADS * SIGNS_PER_THREAD;

    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("scratch.key");
    std::fs::write(&key_path, scratch_seed_hex()).unwrap();
    let manifest = dir.path().join("manifest.jsonl");

    // Pre-create one artifact per sign so every process signs distinct bytes.
    let mut artifacts = Vec::new();
    for i in 0..TOTAL {
        let p = dir.path().join(format!("artifact-{i:02}.txt"));
        std::fs::write(&p, format!("wsign guard stress artifact {i}\n")).unwrap();
        artifacts.push(p);
    }

    // 8 threads x 5 sequential `pl wsign` spawns each = 40 concurrent signs.
    let mut handles = Vec::new();
    for t in 0..THREADS {
        let bin = pl_bin();
        let key = key_path.clone();
        let man = manifest.clone();
        let arts: Vec<PathBuf> = artifacts
            [t * SIGNS_PER_THREAD..(t + 1) * SIGNS_PER_THREAD]
            .to_vec();
        handles.push(std::thread::spawn(move || {
            for (j, a) in arts.iter().enumerate() {
                let out = Command::new(&bin)
                    .arg("wsign")
                    .arg("op=sign")
                    .arg(format!("file={}", a.display()))
                    .arg(format!("desc=guard-stress-t{t}-{j}"))
                    .env("WSIG_KEY", &key)
                    .env("WSIG_MANIFEST", &man)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "pl wsign failed (t{t}-{j}): {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    // Full manifest parse: TOTAL lines, 0 blank, 0 glued, 0 unparseable.
    let bytes = std::fs::read(&manifest).unwrap();
    assert!(bytes.ends_with(b"\n"), "manifest must end with newline");
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), TOTAL, "expected {TOTAL} records");
    let mut descs = std::collections::HashSet::new();
    for l in &lines {
        assert!(!l.is_empty(), "blank line");
        assert!(!l.contains("}{"), "glued line: {l}");
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        for f in ["v", "ts", "key_id", "artifact", "sha256", "sig", "desc"] {
            assert!(v.get(f).is_some(), "missing field {f} in {l}");
        }
        assert!(descs.insert(v["desc"].as_str().unwrap().to_string()));
    }
    assert_eq!(descs.len(), TOTAL, "every sign must appear exactly once");

    // Every artifact got a well-formed .sig sidecar.
    for a in &artifacts {
        let sig_path = format!("{}.sig", a.display());
        let line = std::fs::read_to_string(&sig_path).unwrap();
        let parts: Vec<&str> = line.trim().split(':').collect();
        assert_eq!(parts.len(), 3, "bad sig format in {sig_path}");
        assert_eq!(parts[0], "wsig1");
        assert_eq!(parts[1].len(), 16, "key_id must be 16 hex chars");
        assert_eq!(parts[2].len(), 128, "sig must be 128 hex chars");
    }
}

#[test]
fn pl_sign_repairs_missing_trailing_newline() {
    // Seed a scratch manifest WITHOUT a trailing newline, then sign once
    // through the real binary: the seed line must survive intact and the
    // new record must land on its own line.
    let dir = tempfile::tempdir().unwrap();
    let key_path = dir.path().join("scratch.key");
    std::fs::write(&key_path, scratch_seed_hex()).unwrap();
    let manifest = dir.path().join("manifest.jsonl");
    let seed = r#"{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"seed"}"#;
    std::fs::write(&manifest, seed.as_bytes()).unwrap(); // NO trailing \n

    let artifact = dir.path().join("one.txt");
    std::fs::write(&artifact, b"one").unwrap();
    let out = Command::new(pl_bin())
        .arg("wsign")
        .arg("op=sign")
        .arg(format!("file={}", artifact.display()))
        .arg("desc=repair-probe")
        .env("WSIG_KEY", &key_path)
        .env("WSIG_MANIFEST", &manifest)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "pl wsign failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let bytes = std::fs::read(&manifest).unwrap();
    assert!(bytes.ends_with(b"\n"));
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], seed, "seed line must be byte-identical");
    for l in &lines {
        serde_json::from_str::<serde_json::Value>(l).unwrap();
    }
}
