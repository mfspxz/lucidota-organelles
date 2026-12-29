//! Unforgeable authority at the transport boundary (P0 hardening).
//!
//! Before this module, every external surface (unix socket, MCP stdio, REST)
//! built a [`crate::CallContext`] straight from caller-supplied `caller` +
//! `capabilities` fields, and the host's `authorize()` trusted them. Any
//! peer that could reach a surface could claim any capability — authority
//! was forgeable at the transport boundary.
//!
//! Now: the host is the sole issuer and verifier of **capability grants**.
//! A grant is an HMAC-SHA256-authenticated token (RFC 2104 construction over
//! the SHA-256 primitive, via the `hmac` crate — no hand-rolled crypto)
//! binding a caller identity to a capability set, with an expiry and,
//! optionally, single-use semantics for replay protection. External surfaces
//! authenticate callers by presenting a grant; the host derives the
//! `CallContext` **only** from the verified grant. Caller-supplied
//! capability claims are never read.
//!
//! Fail-closed properties:
//! - no grant, malformed grant, bad signature, expired grant -> denial.
//! - a grant presented under a different caller identity -> denial.
//! - a single-use grant presented twice -> denial. The replay cache is a
//!   [`ReplayStore`]: in-memory by default, or [`FileReplayStore`] (durable,
//!   flock + fsync-before-ack, row-18 seen-seal semantics) so a spent
//!   single-use grant stays spent across host restarts under a stable key.
//! - the grant key is 256 bits from the OS CSPRNG, generated per `Host`;
//!   grants do not survive host restarts, and a host that cannot obtain
//!   randomness refuses to exist rather than minting forgeable grants.

use hmac::{Hmac, Mac};
use organelle_manifest::{canonical_json_checked, unix_now_checked};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Token wire format version.
const GRANT_VERSION: u32 = 1;

/// HMAC-SHA256 over the hex transport form of the grant payload.
type GrantMac = Hmac<Sha256>;

/// The signed body of a grant. Serialized with `canonical_json` so the
/// signed bytes are deterministic.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct GrantPayload {
    v: u32,
    /// Caller identity this grant was issued to.
    sub: String,
    /// The ONLY capabilities this grant confers. Derived from, never added to.
    caps: Vec<String>,
    /// Issued-at / expires-at, unix epoch seconds.
    iat: u64,
    exp: u64,
    /// Unique grant id (hex); replay-tracked when `single_use`.
    jti: String,
    /// When true, the grant is accepted exactly once.
    single_use: bool,
    /// P1 lane 3 — audience: the codon of the ONE organelle this grant may
    /// be presented to. `None` = unscoped (any codon; the pre-lane-3 shape).
    /// `#[serde(default)]` keeps v1 tokens minted before this field existed
    /// verifiable: a missing `aud` verifies as unscoped.
    #[serde(default)]
    aud: Option<String>,
    /// Key epoch this grant was minted under. `#[serde(default)]` = epoch 0
    /// for pre-epoch tokens. Verification accepts the authority's current
    /// epoch and the immediately previous one only. WHO holds keys, when
    /// epochs advance, and how a previous key is retired is operator
    /// custody (row 5, Zack gate) — this field only makes the boundary
    /// enforceable once custody decides.
    #[serde(default)]
    epoch: u64,
}

/// What a verified grant confers on the presenter.
#[derive(Debug, Clone)]
pub struct VerifiedGrant {
    pub caller: String,
    pub capabilities: Vec<String>,
    /// P1 lane 3 — audience this grant is confined to, if any. The host's
    /// `call_with_grant` denies presenting a scoped grant to any other
    /// codon: a grant issued for organelle A cannot invoke organelle B.
    pub audience: Option<String>,
}

/// Why a grant was refused. Never carries the grant value itself
/// (secret-freeze: no credential material in errors, logs, or receipts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantErrorKind {
    Malformed,
    InvalidSignature,
    Expired,
    Replayed,
    WrongEpoch,
    /// The durable replay store could not retire the jti; fail closed
    /// rather than accept a grant whose single-use cannot be recorded.
    ReplayStoreUnavailable,
    /// Grant (jti) or its principal was revoked before expiry.
    Revoked,
    /// Wall clock before epoch / unreadable: expiry cannot be
    /// established, fail closed instead of reading now=0.
    ClockUnavailable,
}

#[derive(Debug, Clone)]
pub struct GrantError {
    pub kind: GrantErrorKind,
}

impl std::fmt::Display for GrantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self.kind {
            GrantErrorKind::Malformed => "malformed grant",
            GrantErrorKind::InvalidSignature => "grant signature invalid",
            GrantErrorKind::Expired => "grant expired",
            GrantErrorKind::Replayed => "grant already used (replay)",
            GrantErrorKind::WrongEpoch => "grant key epoch not accepted",
            GrantErrorKind::ReplayStoreUnavailable => "replay store unavailable",
            GrantErrorKind::Revoked => "grant revoked",
            GrantErrorKind::ClockUnavailable => "clock unavailable",
        };
        write!(f, "{s}")
    }
}

impl std::error::Error for GrantError {}

/// Single-use retirement store (row 18 seen-seal semantics): `retire`
/// atomically records `jti` and reports whether this presentation is the
/// first. `Ok(true)` = first presentation, `Ok(false)` = replay,
/// `Err` = could not record (verification fails closed).
pub trait ReplayStore: Send + Sync {
    fn retire(&mut self, jti: &str, exp: u64, now: u64) -> std::io::Result<bool>;
}

/// Process-memory store: the pre-existing behaviour. A restart forgets
/// spent jtis, so pair it only with a fresh per-boot key (`new()`), where
/// restart invalidates every grant anyway.
#[derive(Default)]
pub struct MemoryReplayStore {
    used: HashMap<String, u64>,
}

impl ReplayStore for MemoryReplayStore {
    fn retire(&mut self, jti: &str, exp: u64, now: u64) -> std::io::Result<bool> {
        self.used.retain(|_, e| *e > now);
        if self.used.contains_key(jti) {
            return Ok(false);
        }
        self.used.insert(jti.to_string(), exp);
        Ok(true)
    }
}

/// Durable store: append-only `jti exp` lines, exclusive flock held across
/// read-check-append, `sync_all` before ack. A spent single-use grant
/// stays spent across restarts (and across processes sharing the file).
/// A malformed/torn line fails closed (`Err`) rather than being skipped:
/// skipping could resurrect a spent jti.
pub struct FileReplayStore {
    path: PathBuf,
}

impl FileReplayStore {
    pub fn open(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        f.sync_all()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::File::open(parent)?.sync_all()?;
            }
        }
        Ok(Self { path })
    }
}

impl ReplayStore for FileReplayStore {
    fn retire(&mut self, jti: &str, exp: u64, now: u64) -> std::io::Result<bool> {
        // NIM-296 row 1 (C1/C2): the on-disk record is `jti exp\n`. A jti
        // containing whitespace/newline would poison the store with
        // malformed lines (permanent fail-closed DoS) or forge extra
        // records. Minted jtis are hex; refuse anything outside a safe
        // token charset before touching the file.
        if jti.is_empty()
            || !jti
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "replay store: jti outside safe token charset",
            ));
        }
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&self.path)?;
        f.lock()?;
        let result = (|| {
            f.seek(SeekFrom::Start(0))?;
            let mut contents = String::new();
            f.read_to_string(&mut contents)?;
            // NIM-296 row 1: an unterminated final line is a torn record
            // (crash mid-append). Appending onto it would concatenate two
            // records into one malformed line; skipping it could resurrect
            // a spent jti. Fail closed until an operator repairs the tail.
            if !contents.is_empty() && !contents.ends_with('\n') {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "replay store: unterminated (torn) final record",
                ));
            }
            for line in contents.lines() {
                if line.is_empty() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let (seen_jti, seen_exp) = match (parts.next(), parts.next(), parts.next()) {
                    (Some(j), Some(e), None) => (j, e),
                    _ => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "replay store: malformed line",
                        ))
                    }
                };
                let seen_exp: u64 = seen_exp.parse().map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "replay store: malformed expiry",
                    )
                })?;
                if seen_jti == jti && seen_exp > now {
                    return Ok(false);
                }
            }
            writeln!(f, "{jti} {exp}")?;
            f.sync_all()?;
            Ok(true)
        })();
        let _ = f.unlock();
        result
    }
}

impl AsRef<Path> for FileReplayStore {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

/// Per-host grant state: the HMAC key, its epoch, and the single-use
/// replay store.
pub struct GrantAuthority {
    key: [u8; 32],
    epoch: u64,
    replay: Box<dyn ReplayStore>,
    /// Revocation lives in the authority itself so every transport
    /// entering via `Host::call_with_grant` enforces it; the
    /// host-boundary PrincipalRegistry layers registration checks on
    /// top but is not on the shipped transport path.
    revoked_jtis: HashSet<String>,
    revoked_principals: HashSet<String>,
}

fn random_bytes(n: usize) -> std::io::Result<Vec<u8>> {
    let mut f = std::fs::File::open("/dev/urandom")?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

impl Default for GrantAuthority {
    /// Fresh CSPRNG key, same fail-closed semantics as `new()`.
    fn default() -> Self {
        Self::new()
    }
}

impl GrantAuthority {
    /// Create with an explicit 256-bit key (operator-provided, e.g. from a
    /// secrets manager or env). The operator owns key distribution and
    /// rotation; grants minted under a stable key survive host restarts.
    pub fn with_key(key: [u8; 32]) -> Self {
        Self::with_key_epoch_and_replay_store(key, 0, Box::new(MemoryReplayStore::default()))
    }

    /// Stable key + durable replay store: single-use grants stay spent
    /// across restarts. This is the production composition when grants
    /// must survive a host restart under an operator-held key.
    pub fn with_key_and_replay_store(key: [u8; 32], replay: Box<dyn ReplayStore>) -> Self {
        Self::with_key_epoch_and_replay_store(key, 0, replay)
    }

    /// Full form: operator key, its epoch, and the replay store. Epoch
    /// advancement / key custody is the operator's (row 5 gate); verify
    /// accepts this epoch and the previous one only.
    /// Swap in a durable replay store (F2 startup attach; host
    /// refuses a second attach). Key/epoch unchanged.
    pub fn set_replay_store(&mut self, replay: Box<dyn ReplayStore>) {
        self.replay = replay;
    }

    pub fn with_key_epoch_and_replay_store(
        key: [u8; 32],
        epoch: u64,
        replay: Box<dyn ReplayStore>,
    ) -> Self {
        GrantAuthority {
            key,
            epoch,
            replay,
            revoked_jtis: HashSet::new(),
            revoked_principals: HashSet::new(),
        }
    }

    /// Create with a fresh 256-bit key from the OS CSPRNG. Fail-closed: if
    /// randomness is unavailable the host must not exist, because every
    /// grant it minted would be forgeable.
    pub fn new() -> Self {
        let bytes = random_bytes(32).expect(
            "grant authority: /dev/urandom unavailable — refusing to run \
             without unforgeable grant keys",
        );
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        GrantAuthority {
            key,
            epoch: 0,
            replay: Box::new(MemoryReplayStore::default()),
            revoked_jtis: HashSet::new(),
            revoked_principals: HashSet::new(),
        }
    }

    /// Revoke one grant by jti, effective immediately on verify.
    pub fn revoke_grant(&mut self, jti: &str) {
        self.revoked_jtis.insert(jti.to_string());
    }

    /// Revoke every grant held by a principal, effective immediately.
    pub fn revoke_principal(&mut self, principal: &str) {
        self.revoked_principals.insert(principal.to_string());
    }

    fn sign(&self, payload_hex: &str) -> String {
        let mut mac = GrantMac::new_from_slice(&self.key).expect("HMAC accepts any key length");
        mac.update(payload_hex.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn mint(
        &self,
        sub: &str,
        aud: Option<&str>,
        caps: Vec<String>,
        ttl_secs: u64,
        single_use: bool,
    ) -> String {
        let now =
            unix_now_checked().expect("grant mint: wall clock before epoch — refusing to mint");
        let jti = hex::encode(random_bytes(16).expect("grant jti: /dev/urandom unavailable"));
        let payload = GrantPayload {
            v: GRANT_VERSION,
            sub: sub.to_string(),
            caps,
            iat: now,
            exp: now.saturating_add(ttl_secs),
            jti,
            single_use,
            aud: aud.map(|a| a.to_string()),
            epoch: self.epoch,
        };
        let payload_hex = hex::encode(
            canonical_json_checked(&serde_json::to_value(&payload).unwrap())
                .expect("grant payload numbers are in canonical domain"),
        );
        let tag = self.sign(&payload_hex);
        format!("{payload_hex}.{tag}")
    }

    /// Issue a multi-use grant: valid for `ttl_secs`, usable for any number
    /// of calls within that window.
    pub fn issue(&self, sub: &str, caps: Vec<String>, ttl_secs: u64) -> String {
        self.mint(sub, None, caps, ttl_secs, false)
    }

    /// Issue a single-use grant: the first presentation is honored, any
    /// replay is denied. For high-risk or exactly-once flows.
    pub fn issue_single_use(&self, sub: &str, caps: Vec<String>, ttl_secs: u64) -> String {
        self.mint(sub, None, caps, ttl_secs, true)
    }

    /// P1 lane 3 — issue a grant scoped (audience-bound) to ONE organelle
    /// codon. Presenting it to any other codon is denied at the host, even
    /// when the capability check would otherwise pass: the grant's domain
    /// cannot escape its intended organelle.
    pub fn issue_scoped(
        &self,
        sub: &str,
        audience_codon: &str,
        caps: Vec<String>,
        ttl_secs: u64,
    ) -> String {
        self.mint(sub, Some(audience_codon), caps, ttl_secs, false)
    }

    /// Scoped + single-use: one presentation, to the one organelle.
    pub fn issue_single_use_scoped(
        &self,
        sub: &str,
        audience_codon: &str,
        caps: Vec<String>,
        ttl_secs: u64,
    ) -> String {
        self.mint(sub, Some(audience_codon), caps, ttl_secs, true)
    }

    /// Verify a grant token. On success returns what the presenter is
    /// authorized as — caller identity and capabilities derived ONLY from
    /// the trusted grant.
    pub fn verify(&mut self, token: &str) -> Result<VerifiedGrant, GrantError> {
        let malformed = || GrantError {
            kind: GrantErrorKind::Malformed,
        };
        let (payload_hex, tag_hex) = token.split_once('.').ok_or_else(malformed)?;
        if payload_hex.is_empty() || tag_hex.is_empty() {
            return Err(malformed());
        }
        // Constant-time signature check (hmac's verify_slice).
        let mut mac = GrantMac::new_from_slice(&self.key).expect("HMAC accepts any key length");
        mac.update(payload_hex.as_bytes());
        let tag = hex::decode(tag_hex).map_err(|_| malformed())?;
        mac.verify_slice(&tag).map_err(|_| GrantError {
            kind: GrantErrorKind::InvalidSignature,
        })?;

        let payload_bytes = hex::decode(payload_hex).map_err(|_| malformed())?;
        let payload: GrantPayload =
            serde_json::from_slice(&payload_bytes).map_err(|_| malformed())?;
        if payload.v != GRANT_VERSION {
            return Err(malformed());
        }
        if payload.sub.is_empty() {
            return Err(malformed());
        }
        if self.revoked_jtis.contains(&payload.jti)
            || self.revoked_principals.contains(&payload.sub)
        {
            return Err(GrantError {
                kind: GrantErrorKind::Revoked,
            });
        }
        let now = match unix_now_checked() {
            Some(n) => n,
            None => {
                return Err(GrantError {
                    kind: GrantErrorKind::ClockUnavailable,
                })
            }
        };
        if payload.exp <= now {
            return Err(GrantError {
                kind: GrantErrorKind::Expired,
            });
        }

        // Epoch window: current and immediately previous only.
        if payload.epoch != self.epoch && !(self.epoch > 0 && payload.epoch == self.epoch - 1) {
            return Err(GrantError {
                kind: GrantErrorKind::WrongEpoch,
            });
        }

        if payload.single_use {
            match self.replay.retire(&payload.jti, payload.exp, now) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(GrantError {
                        kind: GrantErrorKind::Replayed,
                    })
                }
                Err(_) => {
                    return Err(GrantError {
                        kind: GrantErrorKind::ReplayStoreUnavailable,
                    })
                }
            }
        }

        Ok(VerifiedGrant {
            caller: payload.sub,
            capabilities: payload.caps,
            audience: payload.aud,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_multi_use() {
        let mut a = GrantAuthority::new();
        let g = a.issue("alice", vec!["kv.write".to_string()], 300);
        let v = a.verify(&g).unwrap();
        assert_eq!(v.caller, "alice");
        assert_eq!(v.capabilities, vec!["kv.write".to_string()]);
        // Multi-use: second presentation is fine.
        assert!(a.verify(&g).is_ok());
    }

    #[test]
    fn tampered_payload_denied() {
        let mut a = GrantAuthority::new();
        let g = a.issue("alice", vec!["kv.read".to_string()], 300);
        let (payload_hex, tag) = g.split_once('.').unwrap();
        let mut bytes = hex::decode(payload_hex).unwrap();
        // Flip a byte inside the payload; signature must not verify.
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0x01;
        let forged = format!("{}.{}", hex::encode(&bytes), tag);
        let e = a.verify(&forged).unwrap_err();
        assert_eq!(e.kind, GrantErrorKind::InvalidSignature);
    }

    #[test]
    fn escalated_caps_require_resigning() {
        // Attacker takes a valid low-privilege grant and rewrites caps.
        let mut a = GrantAuthority::new();
        let g = a.issue("alice", vec!["kv.read".to_string()], 300);
        let (payload_hex, tag) = g.split_once('.').unwrap();
        let mut payload: GrantPayload =
            serde_json::from_slice(&hex::decode(payload_hex).unwrap()).unwrap();
        payload.caps = vec!["kv.write".to_string(), "admin.*".to_string()];
        let forged = format!(
            "{}.{}",
            hex::encode(canonical_json_checked(&serde_json::to_value(&payload).unwrap()).unwrap()),
            tag
        );
        let e = a.verify(&forged).unwrap_err();
        assert_eq!(e.kind, GrantErrorKind::InvalidSignature);
    }

    #[test]
    fn garbage_denied_as_malformed() {
        let mut a = GrantAuthority::new();
        for bad in ["", "no-dot-here", ".", "zz.zz", "a.b.c"] {
            assert_eq!(
                a.verify(bad).unwrap_err().kind,
                GrantErrorKind::Malformed,
                "input {bad:?}"
            );
        }
    }

    #[test]
    fn expired_denied() {
        let mut a = GrantAuthority::new();
        let g = a.issue("alice", vec![], 0); // exp == now -> expired
                                             // exp <= now is expired even at the same second.
        assert_eq!(a.verify(&g).unwrap_err().kind, GrantErrorKind::Expired);
    }

    #[test]
    fn single_use_replay_denied() {
        let mut a = GrantAuthority::new();
        let g = a.issue_single_use("alice", vec!["kv.write".to_string()], 300);
        assert!(a.verify(&g).is_ok());
        let e = a.verify(&g).unwrap_err();
        assert_eq!(e.kind, GrantErrorKind::Replayed);
    }

    #[test]
    fn revoked_grant_and_principal_fail_verification() {
        let mut a = GrantAuthority::new();
        let g = a.issue("alice", vec!["kv.write".to_string()], 300);
        let (payload_hex, _) = g.split_once('.').unwrap();
        let payload: GrantPayload =
            serde_json::from_slice(&hex::decode(payload_hex).unwrap()).unwrap();
        a.revoke_grant(&payload.jti);
        assert_eq!(a.verify(&g).unwrap_err().kind, GrantErrorKind::Revoked);
        let g2 = a.issue("bob", vec!["kv.write".to_string()], 300);
        assert!(a.verify(&g2).is_ok());
        a.revoke_principal("bob");
        assert_eq!(a.verify(&g2).unwrap_err().kind, GrantErrorKind::Revoked);
    }

    #[test]
    fn scoped_grant_carries_audience() {
        let mut a = GrantAuthority::new();
        let g = a.issue_scoped("alice", "la", vec!["ledger.write".to_string()], 300);
        let v = a.verify(&g).unwrap();
        assert_eq!(v.caller, "alice");
        assert_eq!(v.audience.as_deref(), Some("la"));
        assert_eq!(v.capabilities, vec!["ledger.write".to_string()]);
        // Unscoped grants verify with no audience (pre-lane-3 shape).
        let g2 = a.issue("alice", vec!["ledger.write".to_string()], 300);
        assert_eq!(a.verify(&g2).unwrap().audience, None);
    }

    #[test]
    fn tampered_audience_denied() {
        // Attacker takes a grant scoped to organelle A and re-points it at B.
        let mut a = GrantAuthority::new();
        let g = a.issue_scoped("alice", "la", vec!["ledger.write".to_string()], 300);
        let (payload_hex, tag) = g.split_once('.').unwrap();
        let mut payload: GrantPayload =
            serde_json::from_slice(&hex::decode(payload_hex).unwrap()).unwrap();
        payload.aud = Some("kv".to_string());
        let forged = format!(
            "{}.{}",
            hex::encode(canonical_json_checked(&serde_json::to_value(&payload).unwrap()).unwrap()),
            tag
        );
        let e = a.verify(&forged).unwrap_err();
        assert_eq!(e.kind, GrantErrorKind::InvalidSignature);
    }

    #[test]
    fn pre_audience_token_still_verifies_as_unscoped() {
        // A v1 token minted before `aud` existed (field absent, not null)
        // must still verify, as unscoped. Hand-builds the old wire shape.
        let a = GrantAuthority::new();
        let now = organelle_manifest::unix_now();
        let payload = serde_json::json!({
            "v": 1,
            "sub": "alice",
            "caps": ["kv.read"],
            "iat": now,
            "exp": now + 300,
            "jti": hex::encode(random_bytes(16).unwrap()),
            "single_use": false,
        });
        let payload_hex = hex::encode(canonical_json_checked(&payload).unwrap());
        let token = format!("{payload_hex}.{}", a.sign(&payload_hex));
        let mut a = a;
        let v = a.verify(&token).unwrap();
        assert_eq!(v.caller, "alice");
        assert_eq!(v.audience, None);
    }

    #[test]
    fn cross_host_grant_denied() {
        // A grant minted by another host (different key) is forgeable
        // nowhere: it must fail signature verification here.
        let a = GrantAuthority::new();
        let mut b = GrantAuthority::new();
        let g = a.issue("alice", vec!["kv.write".to_string()], 300);
        assert_eq!(
            b.verify(&g).unwrap_err().kind,
            GrantErrorKind::InvalidSignature
        );
    }

    fn temp_replay_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "grant-replay-{tag}-{}-{}.log",
            std::process::id(),
            hex::encode(random_bytes(6).unwrap())
        ))
    }

    #[test]
    fn single_use_stays_spent_across_restart_with_durable_store() {
        // Row 1 defect: restart with with_key re-accepted a spent grant.
        let path = temp_replay_path("restart");
        let key = [7u8; 32];
        let grant = {
            let mut a = GrantAuthority::with_key_and_replay_store(
                key,
                Box::new(FileReplayStore::open(&path).unwrap()),
            );
            let g = a.issue_single_use("alice", vec!["kv.write".to_string()], 300);
            assert!(a.verify(&g).is_ok());
            g
            // authority dropped == host restart
        };
        let mut b = GrantAuthority::with_key_and_replay_store(
            key,
            Box::new(FileReplayStore::open(&path).unwrap()),
        );
        assert_eq!(
            b.verify(&grant).unwrap_err().kind,
            GrantErrorKind::Replayed,
            "spent single-use grant must not re-accept after restart"
        );
        // Negative control: multi-use grant still verifies after restart.
        let multi = b.issue("alice", vec!["kv.read".to_string()], 300);
        assert!(b.verify(&multi).is_ok());
        assert!(b.verify(&multi).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn epoch_window_accepts_current_and_previous_only() {
        let key = [9u8; 32];
        let old = GrantAuthority::with_key_epoch_and_replay_store(
            key,
            1,
            Box::new(MemoryReplayStore::default()),
        )
        .issue("alice", vec![], 300);
        let mut cur = GrantAuthority::with_key_epoch_and_replay_store(
            key,
            2,
            Box::new(MemoryReplayStore::default()),
        );
        assert!(cur.verify(&old).is_ok(), "previous epoch accepted");
        let ancient = GrantAuthority::with_key_epoch_and_replay_store(
            key,
            0,
            Box::new(MemoryReplayStore::default()),
        )
        .issue("alice", vec![], 300);
        assert_eq!(
            cur.verify(&ancient).unwrap_err().kind,
            GrantErrorKind::WrongEpoch
        );
    }

    #[test]
    fn replay_store_failure_fails_closed() {
        struct BrokenStore;
        impl ReplayStore for BrokenStore {
            fn retire(&mut self, _: &str, _: u64, _: u64) -> std::io::Result<bool> {
                Err(std::io::Error::other("disk gone"))
            }
        }
        let mut a = GrantAuthority::with_key_and_replay_store([3u8; 32], Box::new(BrokenStore));
        let g = a.issue_single_use("alice", vec![], 300);
        assert_eq!(
            a.verify(&g).unwrap_err().kind,
            GrantErrorKind::ReplayStoreUnavailable
        );
    }
}
