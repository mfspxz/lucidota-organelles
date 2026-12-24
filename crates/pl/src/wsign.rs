//! wsign — mandatory Ed25519 work-signing.
//!
//! Standing order (2026-10-12, Zackary): EVERY work product produced by Muse
//! or any subagent gets signed. Signing is part of "done"; unsigned work is
//! unfinished work.
//!
//! Scheme (documented, minimal, auditable):
//! - Primitive: Ed25519 (ed25519-dalek). Private key = 32-byte seed, hex,
//!   mode 600 at `$WSIG_KEY` (REQUIRED, no default — wave-2 row 47 killed
//!   the hardcoded home/workspace paths; unconfigured = fail loud).
//!   Public key = 32-byte verifying key, hex, at `$WSIG_PUBKEY`.
//! - Detached signature file `<artifact>.sig`, one line:
//!   `wsig1:<key_id>:<sig_hex>` where key_id = first 16 hex of
//!   SHA-256(public key bytes) and sig_hex = Ed25519 signature over the
//!   artifact's exact bytes.
//! - Manifest: `$WSIG_MANIFEST` (required, no default), one
//!   JSON object per line: {v, ts, key_id, artifact, sha256, sig, desc}.
//!   Appends go through [`guarded_append`]: flock + newline check +
//!   single write + fsync + read-back verify, mirroring
//!   `bin/wsign-replicate.py` (F-6 writer guard, 2026-11-20; Rust guard
//!   landed Phase 3 via the organelle factory, job `wsign-guard`).
//! - This is separate from the envelope authority key (PL_SIG_KEY, HS256);
//!   the secret freeze on that key is untouched.

use anyhow::{Context, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const SIG_VERSION: &str = "wsig1";

/// Configured wsign paths. All three env vars are REQUIRED and must be
/// non-empty; there are no hardcoded defaults (Android Phase-0 blocker).
/// Resolution fails loud naming every missing variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsignPaths {
    pub key: PathBuf,
    pub pubkey: PathBuf,
    pub manifest: PathBuf,
}

impl WsignPaths {
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let mut missing = Vec::new();
        let mut take = |name: &str| match get(name) {
            Some(v) if !v.trim().is_empty() => PathBuf::from(v),
            _ => {
                missing.push(name.to_string());
                PathBuf::new()
            }
        };
        let paths = WsignPaths {
            key: take("WSIG_KEY"),
            pubkey: take("WSIG_PUBKEY"),
            manifest: take("WSIG_MANIFEST"),
        };
        if missing.is_empty() {
            Ok(paths)
        } else {
            anyhow::bail!(
                "wsign not configured: {} must be set (no hardcoded defaults)",
                missing.join(", ")
            )
        }
    }

    pub fn from_env() -> Result<Self> {
        Self::from_vars(|name| std::env::var(name).ok())
    }
}

fn env_path(name: &str) -> Result<PathBuf> {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => Ok(PathBuf::from(v)),
        _ => anyhow::bail!("wsign not configured: {name} must be set (no hardcoded defaults)"),
    }
}

/// Private key path from `$WSIG_KEY`. Value never leaves this machine in
/// chat, logs, or git — only the path is documented.
pub fn key_path() -> Result<PathBuf> {
    env_path("WSIG_KEY")
}

/// Published verifying key (hex) from `$WSIG_PUBKEY`.
pub fn pubkey_path() -> Result<PathBuf> {
    env_path("WSIG_PUBKEY")
}

/// Manifest path from `$WSIG_MANIFEST`.
pub fn manifest_path() -> Result<PathBuf> {
    env_path("WSIG_MANIFEST")
}

pub fn key_id(vk: &VerifyingKey) -> String {
    let h = Sha256::digest(vk.as_bytes());
    hex_encode(&h[..8])
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        anyhow::bail!("odd-length hex");
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| anyhow::anyhow!(e)))
        .collect()
}

/// Generate a fresh Ed25519 keypair. Refuses to overwrite an existing key —
/// rotation is Zackary's explicit action (secret freeze), never automatic.
pub fn keygen() -> Result<String> {
    let kp = key_path()?;
    if kp.exists() {
        anyhow::bail!(
            "key already exists at {} — refusing to overwrite (rotation is Zackary's call)",
            kp.display()
        );
    }
    let seed = read_urandom32().context("reading /dev/urandom")?;
    if let Some(p) = kp.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(&kp, hex_encode(&seed))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&kp, std::fs::Permissions::from_mode(0o600))?;
    }
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key();
    std::fs::write(pubkey_path()?, hex_encode(vk.as_bytes()))?;
    Ok(key_id(&vk))
}

#[cfg(unix)]
fn read_urandom32() -> Result<[u8; 32]> {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom")?;
    let mut b = [0u8; 32];
    f.read_exact(&mut b)?;
    Ok(b)
}

#[cfg(not(unix))]
fn read_urandom32() -> Result<[u8; 32]> {
    anyhow::bail!("/dev/urandom keygen is unix-only on this host")
}

fn load_signing_key() -> Result<SigningKey> {
    let kp = key_path()?;
    let raw =
        std::fs::read_to_string(&kp).with_context(|| format!("reading key {}", kp.display()))?;
    let bytes = hex_decode(&raw)?;
    if bytes.len() != 32 {
        anyhow::bail!("key {} is {} bytes, want 32", kp.display(), bytes.len());
    }
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&bytes);
    Ok(SigningKey::from_bytes(&seed))
}

fn load_verify_key(path: Option<&str>) -> Result<VerifyingKey> {
    let p = match path { Some(p) => PathBuf::from(p), None => pubkey_path()? };
    let raw =
        std::fs::read_to_string(&p).with_context(|| format!("reading pubkey {}", p.display()))?;
    let bytes = hex_decode(&raw)?;
    if bytes.len() != 32 {
        anyhow::bail!("pubkey {} is {} bytes, want 32", p.display(), bytes.len());
    }
    let mut b = [0u8; 32];
    b.copy_from_slice(&bytes);
    VerifyingKey::from_bytes(&b).map_err(|e| anyhow::anyhow!("bad pubkey: {}", e))
}

pub struct SignRecord {
    pub key_id: String,
    pub sha256: String,
    pub sig_hex: String,
}

/// Guarded manifest append — the exact Rust mirror of
/// `bin/wsign-replicate.py` `guarded_append()`, plus an flock held across
/// the whole operation. Generated by the organelle factory (job
/// `wsign-guard`, unit u1, provider deepseek, 9/9 assembly tests green)
/// and landed verbatim here; see the F-6 repair reports for why each
/// step exists (three gluings in one day, all from appends landing when
/// the tail lacked a trailing newline).
///
/// Steps, in order, no reordering: (0) validate the record parses as
/// JSON and has no trailing newline, before touching the file; (1) open
/// read+append+create; (2) blocking `flock` (fs2 `lock_exclusive`) held
/// until return; (3) newline check — if the file is non-empty and does
/// not end with `\n`, append `\n` FIRST as its own fsync'd write;
/// (4) write `record + \n` in ONE `write_all`, then `sync_all`;
/// (5) read-back verify — the tail bytes must equal the line written
/// AND parse as JSON equal to the input; (6) explicit unlock (error
/// ignored: dropping the `File` releases the flock regardless).
///
/// A failed verify does NOT roll the write back: file state is unknown
/// at that point, and the caller must surface the error, never silently
/// retry into a possibly-half-written line.
pub fn guarded_append(manifest: &Path, record_json: &str) -> anyhow::Result<()> {
    // (0) VALIDATE FIRST
    let parsed: serde_json::Value = serde_json::from_str(record_json)?;
    if record_json.ends_with('\n') {
        anyhow::bail!("record_json must not end with newline");
    }

    // (1) OPEN
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(manifest)?;

    // (2) LOCK
    fs2::FileExt::lock_exclusive(&file)?;

    // (3) NEWLINE CHECK
    let size = file.seek(SeekFrom::End(0))?;
    if size > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0u8; 1];
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            file.seek(SeekFrom::End(0))?;
            file.write_all(b"\n")?;
            file.sync_all()?;
        }
    }

    // (4) SINGLE WRITE
    let line = format!("{record_json}\n");
    file.seek(SeekFrom::End(0))?;
    file.write_all(line.as_bytes())?;
    file.sync_all()?;

    // (5) READ-BACK VERIFY
    let new_size = file.seek(SeekFrom::End(0))?;
    let line_len = line.len() as u64;
    if new_size < line_len {
        let _ = fs2::FileExt::unlock(&file);
        anyhow::bail!("read-back verify failed: file too short");
    }
    file.seek(SeekFrom::Start(new_size - line_len))?;
    let mut buf = vec![0u8; line.len()];
    file.read_exact(&mut buf)?;
    if buf != line.as_bytes() {
        let _ = fs2::FileExt::unlock(&file);
        anyhow::bail!("read-back verify failed: bytes mismatch");
    }
    let read_back: serde_json::Value = match serde_json::from_slice(&buf) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs2::FileExt::unlock(&file);
            return Err(anyhow::Error::from(e));
        }
    };
    if read_back != parsed {
        let _ = fs2::FileExt::unlock(&file);
        anyhow::bail!("read-back verify failed: json mismatch");
    }

    // (6) UNLOCK
    let _ = fs2::FileExt::unlock(&file);

    Ok(())
}

/// Sign a file's exact bytes. Writes `<file>.sig`, appends the manifest.
pub fn sign_file(path: &str, desc: &str) -> Result<SignRecord> {
    let bytes = std::fs::read(path).with_context(|| format!("reading artifact {}", path))?;
    let sk = load_signing_key()?;
    let vk = sk.verifying_key();
    let kid = key_id(&vk);
    let digest = hex_encode(&Sha256::digest(&bytes));
    let sig: Signature = sk.sign(&bytes);
    let sig_hex = hex_encode(&sig.to_bytes());

    let sig_line = format!("{}:{}:{}\n", SIG_VERSION, kid, sig_hex);
    std::fs::write(format!("{}.sig", path), &sig_line)?;

    let mp = manifest_path()?;
    if let Some(p) = mp.parent() {
        std::fs::create_dir_all(p)?;
    }
    let rec = serde_json::json!({
        "v": SIG_VERSION,
        "ts": crate::time::now_iso(),
        "key_id": kid,
        "artifact": path,
        "sha256": digest,
        "sig": sig_hex,
        "desc": desc,
    });
    guarded_append(&mp, &serde_json::to_string(&rec)?)?;

    Ok(SignRecord {
        key_id: kid,
        sha256: digest,
        sig_hex,
    })
}

/// Verify `<file>` against `<file>.sig` (or an explicit sig path).
pub fn verify_file(path: &str, sig_path: Option<&str>, pubkey: Option<&str>) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("reading artifact {}", path))?;
    let sp = sig_path
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}.sig", path));
    let line = std::fs::read_to_string(&sp).with_context(|| format!("reading sig {}", sp))?;
    let parts: Vec<&str> = line.trim().split(':').collect();
    if parts.len() != 3 || parts[0] != SIG_VERSION {
        anyhow::bail!("sig {}: bad format (want wsig1:<key_id>:<sig_hex>)", sp);
    }
    let sig_bytes = hex_decode(parts[2])?;
    if sig_bytes.len() != 64 {
        anyhow::bail!("sig {}: {} bytes, want 64", sp, sig_bytes.len());
    }
    let mut b = [0u8; 64];
    b.copy_from_slice(&sig_bytes);
    let sig = Signature::from_bytes(&b);
    let vk = load_verify_key(pubkey)?;
    vk.verify(&bytes, &sig)
        .map_err(|e| anyhow::anyhow!("SIGNATURE INVALID for {}: {}", path, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("wsign-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip_sign_verify() {
        let d = tmpdir();
        let f = d.join("work.txt");
        std::fs::write(&f, b"agent work product").unwrap();
        // exercise crypto directly (no key files touched)
        let seed = [7u8; 32];
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key();
        let bytes = std::fs::read(&f).unwrap();
        let sig = sk.sign(&bytes);
        assert!(vk.verify(&bytes, &sig).is_ok());
        let mut tampered = bytes.clone();
        tampered[0] ^= 1;
        assert!(vk.verify(&tampered, &sig).is_err());
        let kid = key_id(&vk);
        assert_eq!(kid.len(), 16);
        assert!(kid.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn paths_require_all_env_no_defaults() {
        // Negative control (row 47): unconfigured fails loud, naming vars.
        let err = WsignPaths::from_vars(|_| None).unwrap_err().to_string();
        assert!(err.contains("WSIG_KEY"), "{err}");
        assert!(err.contains("WSIG_PUBKEY"), "{err}");
        assert!(err.contains("WSIG_MANIFEST"), "{err}");
        // Empty counts as missing.
        assert!(WsignPaths::from_vars(|n| Some(if n == "WSIG_KEY" {
            "  ".into()
        } else {
            "/x".into()
        }))
        .is_err());
        let ok = WsignPaths::from_vars(|n| Some(format!("/cfg/{n}"))).unwrap();
        assert_eq!(ok.key, PathBuf::from("/cfg/WSIG_KEY"));
        assert_eq!(ok.pubkey, PathBuf::from("/cfg/WSIG_PUBKEY"));
        assert_eq!(ok.manifest, PathBuf::from("/cfg/WSIG_MANIFEST"));
    }

    #[test]
    fn sig_line_format() {
        let line = format!(
            "{}:{}:{}\n",
            SIG_VERSION,
            "abcdef0123456789",
            "00".repeat(64)
        );
        let parts: Vec<&str> = line.trim().split(':').collect();
        assert_eq!(parts, vec!["wsig1", "abcdef0123456789", &"00".repeat(64)]);
    }

    // Guarded-append tests, ported verbatim from the factory unit
    // (job wsign-guard, u1) so the landed code carries its own proof.
    // Every test uses its own fresh temp subdir (removed at the end);
    // none touches the live manifest.

    fn fresh_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "wsign_guard_test_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cleanup(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn guard_appends_to_empty_file() {
        let dir = fresh_dir("empty");
        let manifest = dir.join("manifest.jsonl");
        let rec = r#"{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"d"}"#;
        guarded_append(&manifest, rec).unwrap();
        let bytes = std::fs::read(&manifest).unwrap();
        let expected = format!("{rec}\n");
        assert_eq!(bytes, expected.as_bytes());
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed.get("sig").and_then(|v| v.as_str()), Some("cc"));
        cleanup(&dir);
    }

    #[test]
    fn guard_appends_to_clean_tail() {
        let dir = fresh_dir("clean");
        let manifest = dir.join("manifest.jsonl");
        let r1 = r#"{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"one"}"#;
        let r2 = r#"{"v":"wsig1","ts":"2026-11-20T00:00:01Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"two"}"#;
        let r3 = r#"{"v":"wsig1","ts":"2026-11-20T00:00:02Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"three"}"#;
        let seed = format!("{r1}\n{r2}\n");
        std::fs::write(&manifest, seed.as_bytes()).unwrap();
        guarded_append(&manifest, r3).unwrap();
        let bytes = std::fs::read(&manifest).unwrap();
        assert!(bytes.ends_with(b"\n"));
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        for l in &lines {
            serde_json::from_str::<serde_json::Value>(l).unwrap();
        }
        assert_eq!(lines[0], r1);
        assert_eq!(lines[1], r2);
        cleanup(&dir);
    }

    #[test]
    fn guard_repairs_missing_trailing_newline() {
        let dir = fresh_dir("repair");
        let manifest = dir.join("manifest.jsonl");
        let r1 = r#"{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"one"}"#;
        let r2 = r#"{"v":"wsig1","ts":"2026-11-20T00:00:01Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"two"}"#;
        std::fs::write(&manifest, r1.as_bytes()).unwrap();
        guarded_append(&manifest, r2).unwrap();
        let bytes = std::fs::read(&manifest).unwrap();
        assert!(bytes.ends_with(b"\n"));
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        for l in &lines {
            serde_json::from_str::<serde_json::Value>(l).unwrap();
        }
        assert_eq!(lines[0], r1);
        cleanup(&dir);
    }

    #[test]
    fn guard_rejects_invalid_json() {
        let dir = fresh_dir("invalid");
        let manifest = dir.join("manifest.jsonl");
        let seed = b"{\"a\":1}\n";
        std::fs::write(&manifest, seed).unwrap();
        let before = std::fs::read(&manifest).unwrap();
        let res = guarded_append(&manifest, "{not json");
        assert!(res.is_err());
        let after = std::fs::read(&manifest).unwrap();
        assert_eq!(before, after);
        cleanup(&dir);
    }

    #[test]
    fn guard_rejects_trailing_newline_input() {
        let dir = fresh_dir("trailnl");
        let manifest = dir.join("manifest.jsonl");
        let seed = b"{\"a\":1}\n";
        std::fs::write(&manifest, seed).unwrap();
        let before = std::fs::read(&manifest).unwrap();
        let res = guarded_append(&manifest, "{\"a\":2}\n");
        assert!(res.is_err());
        let after = std::fs::read(&manifest).unwrap();
        assert_eq!(before, after);
        cleanup(&dir);
    }

    #[test]
    fn guard_rejects_missing_parent() {
        let dir = fresh_dir("noparent");
        let manifest = dir.join("nonexistent_subdir").join("manifest.jsonl");
        let res = guarded_append(&manifest, "{\"a\":1}");
        assert!(res.is_err());
        cleanup(&dir);
    }

    #[test]
    fn guard_concurrent_stress_no_gluing() {
        use std::collections::HashSet;
        use std::sync::Arc;
        let dir = fresh_dir("stress1");
        let manifest = Arc::new(dir.join("manifest.jsonl"));
        let mut handles = Vec::new();
        for t in 0..8u32 {
            let m = Arc::clone(&manifest);
            handles.push(std::thread::spawn(move || {
                for seq in 0..25u32 {
                    let rec = format!(
                        r#"{{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"t{}-{}"}}"#,
                        t, seq
                    );
                    guarded_append(&m, &rec).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let bytes = std::fs::read(&*manifest).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 200);
        let mut seen: HashSet<(u32, u32)> = HashSet::new();
        for l in &lines {
            assert!(!l.is_empty(), "blank line");
            assert!(!l.contains("}{"), "glued line");
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            let desc = v.get("desc").and_then(|x| x.as_str()).unwrap();
            let rest = desc.strip_prefix('t').unwrap();
            let mut parts = rest.split('-');
            let t: u32 = parts.next().unwrap().parse().unwrap();
            let seq: u32 = parts.next().unwrap().parse().unwrap();
            assert!(seen.insert((t, seq)), "duplicate");
        }
        assert_eq!(seen.len(), 200);
        cleanup(&dir);
    }

    #[test]
    fn guard_concurrent_stress_repairs_shared_tail() {
        use std::sync::Arc;
        let dir = fresh_dir("stress2");
        let manifest = Arc::new(dir.join("manifest.jsonl"));
        let seed = r#"{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"seed"}"#;
        std::fs::write(&*manifest, seed.as_bytes()).unwrap();
        let mut handles = Vec::new();
        for t in 0..4u32 {
            let m = Arc::clone(&manifest);
            handles.push(std::thread::spawn(move || {
                for seq in 0..10u32 {
                    let rec = format!(
                        r#"{{"v":"wsig1","ts":"2026-11-20T00:00:00Z","key_id":"aa","artifact":"a","sha256":"bb","sig":"cc","desc":"t{}-{}"}}"#,
                        t, seq
                    );
                    guarded_append(&m, &rec).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let bytes = std::fs::read(&*manifest).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 41);
        for l in &lines {
            assert!(!l.is_empty());
            assert!(!l.contains("}{"));
            serde_json::from_str::<serde_json::Value>(l).unwrap();
        }
        assert_eq!(lines[0], seed);
        cleanup(&dir);
    }
}
