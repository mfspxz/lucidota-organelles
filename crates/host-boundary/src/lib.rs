//! Host boundary — closes the A01–A05 class by construction.
//!
//! Promoted from the Sun Eater convergence scaffold
//! (`sun-eater/convergence/scaffold/host-boundary`) into the organelles
//! workspace as a real crate (WIRING-DESIGN §1.5, wave 2 task 2.1).
//!
//! In guardwire v6 the RUN supplies the host secret (A01), operator
//! identity (A02), provenance (A03), resource permissions (A04) and
//! promotion authority (A05). This crate is the fix: every one of those
//! values enters ONLY through [`HostConfig`], which is constructed on the
//! host side — from an operator-provided key, the host environment, or the
//! estate keystore ([`ref_keystore`]) — and never from run/scenario data.
//! The run side can only describe work ([`ScenarioWork`]); its schema
//! rejects authority-shaped fields outright (`deny_unknown_fields`).
//!
//! Grants are issued and verified by organelle-host's `GrantAuthority`
//! (HMAC-SHA256, mandatory expiry, jti single-use replay cache, audience
//! binding) — the estate's sole grant issuer/verifier (A06). On top of it
//! sits the minimal principal registry (A07, previously MISSING
//! estate-wide): principals are named, grants issue only to registered
//! principals, requested capabilities may never exceed the principal's
//! registered ceiling (attenuation bound), and revocation lives here —
//! GrantAuthority itself has no revocation list, so the registry keeps a
//! revoked-jti set and a per-principal status, both checked on every
//! verification (A09 at the host layer).

use organelle_host::{GrantAuthority, GrantError, GrantErrorKind, VerifiedGrant};
use ref_keystore::{KeyRole, Keystore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

/// Default environment variable a host uses to hand the grant key to
/// [`HostConfig::from_env`]: 64 hex characters (32 bytes). Host-side only;
/// nothing in run data can name or influence it.
pub const GRANT_KEY_ENV: &str = "HOST_BOUNDARY_GRANT_KEY_HEX";

/// Domain-separation message the keystore signs to derive a grant key in
/// [`HostConfig::from_keystore`]. Ed25519 signatures are deterministic, so
/// the derived key — and therefore every grant — survives host restarts as
/// long as the keystore does, while the keystore's secret bytes never
/// leave the keystore.
const GRANT_KEY_DERIVATION_MSG: &[u8] = b"lucidota.host-boundary.grant-key.v1";

/// Wave90: grants are short-lived; a ttl beyond a day (or u64::MAX,
/// saturating expiry into permanence) is refused at issuance.
pub const MAX_GRANT_TTL_SECS: u64 = 86_400;
const MAX_IDENTITY_CHARS: usize = 256;
const MAX_CAPABILITIES: usize = 256;
const MAX_DELEGATION_DEPTH: usize = 8;

fn is_invisible_format(c: char) -> bool {
    // Wave159: extended set (variation selectors, tag chars, Hangul
    // fillers, soft hyphen, word joiners) — lookalike identities.
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
/// Canonical identity: non-blank, unpadded, no control/invisible
/// format chars, bounded. Padded/invisible variants must not become
/// distinct principals/capabilities/audiences.
fn canonical_identity(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= MAX_IDENTITY_CHARS
        && !s.chars().any(|c| c.is_control() || is_invisible_format(c))
}
fn bounded(s: &str) -> String {
    // Wave124: mask invisible/bidi lookalikes, mark truncation.
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}

// ---------------------------------------------------------------------------
// Host-side value types (the A01–A05 + A15 entry points)
// ---------------------------------------------------------------------------

/// Opaque handle to secret material held by the host. The key bytes never
/// cross this API; only the key's identity does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSecret {
    /// A10: key versioning rides on kid + retired-version rejection.
    pub key_id: String,
}

/// Registered principal identifier (A07). The field is private on purpose:
/// a string the run side invents is not a `PrincipalId` — values of this
/// type are minted only by [`PrincipalRegistry::register`] and
/// [`PrincipalRegistry::principal`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PrincipalId(String);

impl PrincipalId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PrincipalId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Reference to a signed resource-policy manifest held by the host (A04).
/// In production this names a litebox signed manifest; tampered limits
/// invalidate the grant (lane 3 evidence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePolicyRef(pub String);

/// Reference to a verified GrantAuthority capability grant (A05). Promotion
/// authority is this capability, never a scenario field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityRef(pub String);

/// Host clock source (A15). The kernel stays zero-clock; `now` enters only
/// through here, sampled once per run by the host.
#[derive(Debug, Clone, Copy, Default)]
pub struct HostClock;

impl HostClock {
    /// Seconds since epoch, sampled once per run by the host.
    pub fn now(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Principal registry (A07) + revocation (A09)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalStatus {
    Active,
    Revoked,
}

/// One registered principal. Read-only from outside the registry; status
/// changes go through [`PrincipalRegistry::revoke_principal`].
#[derive(Debug, Clone)]
pub struct PrincipalRecord {
    pub id: PrincipalId,
    pub display_name: String,
    /// Capability ceiling: a grant for this principal may never carry a
    /// capability outside this set (attenuation bound, A08 direction).
    pub max_capabilities: Vec<String>,
    /// When set, every grant for this principal is audience-bound to this
    /// codon (GrantAuthority `aud` binding).
    pub audience: Option<String>,
    pub status: PrincipalStatus,
}

/// Registration input for one principal (host-side data).
#[derive(Debug, Clone)]
pub struct PrincipalSpec {
    pub name: String,
    pub display_name: String,
    pub max_capabilities: Vec<String>,
    pub audience: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    UnknownPrincipal(String),
    DuplicatePrincipal(String),
    InvalidPrincipalName,
    /// Registration/issuance input is not canonical (padded,
    /// invisible, duplicate, oversized, ttl beyond the cap).
    InvalidRegistration(String),
    PrincipalRevoked(String),
    /// Requested capabilities exceed the principal's registered ceiling.
    CapabilityEscalation {
        principal: String,
        requested: Vec<String>,
    },
    /// The grant's jti is on the registry's revocation list (A09).
    GrantRevoked,
    /// GrantAuthority refused the token (malformed, bad signature,
    /// expired, replayed).
    Grant(GrantErrorKind),
    /// A cryptographically verified token whose payload could not be read
    /// back — should be impossible; fail closed anyway.
    MalformedToken,
    /// Delegation would widen authority (capability, audience or
    /// lifetime beyond the parent grant) — ceilings only narrow.
    DelegationWidening(String),
    /// A delegated grant whose parent chain is revoked, inactive or
    /// too deep at verification time.
    DelegationChainBroken(String),
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegistryError::UnknownPrincipal(n) => write!(f, "unknown principal: {}", bounded(n)),
            RegistryError::DuplicatePrincipal(n) => {
                write!(f, "principal already registered: {}", bounded(n))
            }
            RegistryError::InvalidPrincipalName => write!(f, "principal name must not be empty"),
            RegistryError::InvalidRegistration(w) => {
                write!(f, "invalid registration: {}", bounded(w))
            }
            RegistryError::PrincipalRevoked(n) => write!(f, "principal revoked: {}", bounded(n)),
            RegistryError::CapabilityEscalation {
                principal,
                requested,
            } => {
                write!(
                    f,
                    "capabilities {:?} exceed {}'s registered ceiling",
                    requested
                        .iter()
                        .take(8)
                        .map(|c| bounded(c))
                        .collect::<Vec<_>>(),
                    bounded(principal)
                )
            }
            RegistryError::GrantRevoked => write!(f, "grant revoked"),
            RegistryError::Grant(kind) => write!(f, "grant refused: {kind:?}"),
            RegistryError::MalformedToken => write!(f, "verified grant payload unreadable"),
            RegistryError::DelegationWidening(w) => {
                write!(f, "delegation widens authority: {}", bounded(w))
            }
            RegistryError::DelegationChainBroken(w) => {
                write!(f, "delegation chain broken: {}", bounded(w))
            }
        }
    }
}

impl std::error::Error for RegistryError {}

impl From<GrantError> for RegistryError {
    fn from(e: GrantError) -> Self {
        RegistryError::Grant(e.kind)
    }
}

/// The minimal principal registry: named principals plus the estate's sole
/// grant authority. The authority never leaves this struct — the only way
/// to obtain a token is `issue_*` here, and the only sanctioned way to
/// verify one is [`PrincipalRegistry::verify_grant`], which layers the
/// registry's own checks (principal still registered and active, jti not
/// revoked) on top of GrantAuthority's cryptographic verification.
pub struct PrincipalRegistry {
    authority: GrantAuthority,
    principals: HashMap<String, PrincipalRecord>,
    /// A09: grant-level revocation. GrantAuthority tracks single-use jtis
    /// for replay, but has no revocation list; this set is where host
    /// grant revocation lives.
    revoked_jtis: HashSet<String>,
    /// Row 61 delegation edges: child grant jti -> (parent grant jti,
    /// parent principal). Checked on every verification of a delegated
    /// grant, so revoking a parent grant or principal kills the whole
    /// subtree. In-memory like the rest of the registry; persistence
    /// across restart remains rows 18/64 work.
    delegations: HashMap<String, (String, String)>,
}

/// Debug shows shape only — never the authority's key material
/// (secret-freeze: no credential material in logs or receipts).
impl std::fmt::Debug for PrincipalRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrincipalRegistry")
            .field("principals", &self.principals.keys().collect::<Vec<_>>())
            .field("revoked_jtis", &self.revoked_jtis.len())
            .finish_non_exhaustive()
    }
}

fn check_ttl(ttl_secs: u64) -> Result<(), RegistryError> {
    if ttl_secs > MAX_GRANT_TTL_SECS {
        return Err(RegistryError::InvalidRegistration(format!(
            "grant ttl_secs {ttl_secs} exceeds cap {MAX_GRANT_TTL_SECS}"
        )));
    }
    Ok(())
}

impl PrincipalRegistry {
    pub fn new(authority: GrantAuthority) -> Self {
        PrincipalRegistry {
            authority,
            principals: HashMap::new(),
            revoked_jtis: HashSet::new(),
            delegations: HashMap::new(),
        }
    }

    /// Register a principal (host-side operation; whoever holds the
    /// registry is the host). Returns the principal's id — one of only two
    /// ways a `PrincipalId` comes into existence.
    pub fn register(&mut self, spec: PrincipalSpec) -> Result<PrincipalId, RegistryError> {
        if spec.name.trim().is_empty() {
            return Err(RegistryError::InvalidPrincipalName);
        }
        if !canonical_identity(&spec.name) {
            return Err(RegistryError::InvalidRegistration(
                "principal name must be canonical".into(),
            ));
        }
        // Wave124: display_name was unvalidated (blank/bidi/huge).
        if !canonical_identity(&spec.display_name) {
            return Err(RegistryError::InvalidRegistration(
                "display name must be canonical".into(),
            ));
        }
        if spec.max_capabilities.len() > MAX_CAPABILITIES {
            return Err(RegistryError::InvalidRegistration(
                "too many ceiling capabilities".into(),
            ));
        }
        let mut seen_caps: HashSet<&str> = HashSet::new();
        for cap in &spec.max_capabilities {
            if !canonical_identity(cap) || !seen_caps.insert(cap.as_str()) {
                return Err(RegistryError::InvalidRegistration(
                    "ceiling capabilities must be canonical and unique".into(),
                ));
            }
        }
        if let Some(aud) = &spec.audience {
            if !canonical_identity(aud) {
                return Err(RegistryError::InvalidRegistration(
                    "audience must be canonical".into(),
                ));
            }
        }
        if self.principals.contains_key(&spec.name) {
            return Err(RegistryError::DuplicatePrincipal(spec.name));
        }
        let id = PrincipalId(spec.name.clone());
        self.principals.insert(
            spec.name,
            PrincipalRecord {
                id: id.clone(),
                display_name: spec.display_name,
                max_capabilities: spec.max_capabilities,
                audience: spec.audience,
                status: PrincipalStatus::Active,
            },
        );
        Ok(id)
    }

    /// Look up a registered principal's id (the other way a `PrincipalId`
    /// comes into existence).
    pub fn principal(&self, name: &str) -> Option<PrincipalId> {
        self.principals.get(name).map(|r| r.id.clone())
    }

    pub fn record(&self, id: &PrincipalId) -> Option<&PrincipalRecord> {
        self.principals.get(id.as_str())
    }

    /// A09, principal level: after revocation, every grant this principal
    /// holds fails [`PrincipalRegistry::verify_grant`] immediately, even
    /// if it is unexpired and cryptographically valid.
    pub fn revoke_principal(&mut self, id: &PrincipalId) -> Result<(), RegistryError> {
        let record = self
            .principals
            .get_mut(id.as_str())
            .ok_or_else(|| RegistryError::UnknownPrincipal(id.to_string()))?;
        record.status = PrincipalStatus::Revoked;
        Ok(())
    }

    /// A09, grant level: revoke one grant by its jti (readable from the
    /// token's payload — the payload is integrity-protected, not secret).
    pub fn revoke_grant(&mut self, jti: &str) {
        // Wave124: invalid/oversized jtis are not stored (unbounded
        // revocation-set growth via garbage identities).
        if canonical_identity(jti) {
            self.revoked_jtis.insert(jti.to_string());
        }
    }

    fn issuance_record(&self, id: &PrincipalId) -> Result<&PrincipalRecord, RegistryError> {
        let record = self
            .principals
            .get(id.as_str())
            .ok_or_else(|| RegistryError::UnknownPrincipal(id.to_string()))?;
        if record.status == PrincipalStatus::Revoked {
            return Err(RegistryError::PrincipalRevoked(id.to_string()));
        }
        Ok(record)
    }

    fn check_ceiling(
        record: &PrincipalRecord,
        caps: &[String],
    ) -> Result<Vec<String>, RegistryError> {
        if caps.len() > MAX_CAPABILITIES {
            return Err(RegistryError::InvalidRegistration(
                "too many requested capabilities".into(),
            ));
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for cap in caps {
            if !canonical_identity(cap) || !seen.insert(cap.as_str()) {
                return Err(RegistryError::InvalidRegistration(
                    "requested capabilities must be canonical and unique".into(),
                ));
            }
        }
        let ceiling: HashSet<&str> = record.max_capabilities.iter().map(|c| c.as_str()).collect();
        let over: Vec<String> = caps
            .iter()
            .filter(|c| !ceiling.contains(c.as_str()))
            .cloned()
            .collect();
        if !over.is_empty() {
            return Err(RegistryError::CapabilityEscalation {
                principal: record.id.to_string(),
                requested: over,
            });
        }
        Ok(caps.to_vec())
    }

    /// Issue a multi-use grant to a registered, active principal.
    /// Capabilities must fit inside the principal's registered ceiling.
    /// Expiry is mandatory (GrantAuthority binds `exp = now + ttl`).
    pub fn issue_grant(
        &self,
        id: &PrincipalId,
        caps: &[String],
        ttl_secs: u64,
    ) -> Result<String, RegistryError> {
        check_ttl(ttl_secs)?;
        let record = self.issuance_record(id)?;
        let caps = Self::check_ceiling(record, caps)?;
        Ok(match &record.audience {
            Some(aud) => self
                .authority
                .issue_scoped(id.as_str(), aud, caps, ttl_secs),
            None => self.authority.issue(id.as_str(), caps, ttl_secs),
        })
    }

    /// Issue a single-use grant (jti replay-tracked by GrantAuthority).
    pub fn issue_single_use_grant(
        &self,
        id: &PrincipalId,
        caps: &[String],
        ttl_secs: u64,
    ) -> Result<String, RegistryError> {
        check_ttl(ttl_secs)?;
        let record = self.issuance_record(id)?;
        let caps = Self::check_ceiling(record, caps)?;
        Ok(match &record.audience {
            Some(aud) => self
                .authority
                .issue_single_use_scoped(id.as_str(), aud, caps, ttl_secs),
            None => self.authority.issue_single_use(id.as_str(), caps, ttl_secs),
        })
    }

    /// Verify a grant token: GrantAuthority first (signature, expiry,
    /// single-use replay), then the registry's own state — the token's jti
    /// must not be revoked, and its principal must still be registered and
    /// active. Identity and capabilities come only from the verified grant.
    pub fn verify_grant(&mut self, token: &str) -> Result<VerifiedGrant, RegistryError> {
        let verified = self.authority.verify(token)?;
        // The token is authenticated now; reading its jti back is safe.
        let jti = token_jti(token).ok_or(RegistryError::MalformedToken)?;
        if self.revoked_jtis.contains(&jti) {
            return Err(RegistryError::GrantRevoked);
        }
        let record = self
            .principals
            .get(&verified.caller)
            .ok_or_else(|| RegistryError::UnknownPrincipal(verified.caller.clone()))?;
        if record.status == PrincipalStatus::Revoked {
            return Err(RegistryError::PrincipalRevoked(verified.caller.clone()));
        }
        // Ceiling re-checked at verify time, not only at issuance.
        Self::check_ceiling(record, &verified.capabilities)?;
        // Wave90: an audience-bound principal's grants must carry
        // that audience — a same-key token minted elsewhere without
        // (or with another) audience is not this principal's scoped
        // authority. Unbound principals may hold delegated scoped
        // tokens, so the check is one-directional.
        if let Some(aud) = &record.audience {
            if verified.audience.as_deref() != Some(aud.as_str()) {
                return Err(RegistryError::DelegationWidening(
                    "grant audience does not match principal audience".into(),
                ));
            }
        }
        self.check_delegation_chain(&jti)?;
        Ok(verified)
    }

    /// Walk a delegated grant's parent chain (row 61): every parent
    /// grant must be unrevoked and every parent principal still
    /// registered and active. Depth-bounded and cycle-safe.
    fn check_delegation_chain(&self, jti: &str) -> Result<(), RegistryError> {
        let mut current = jti.to_string();
        let mut seen: HashSet<String> = HashSet::new();
        for _ in 0..=MAX_DELEGATION_DEPTH {
            let Some((parent_jti, parent_principal)) = self.delegations.get(&current) else {
                return Ok(());
            };
            if !seen.insert(current.clone()) {
                return Err(RegistryError::DelegationChainBroken(
                    "cycle in delegation chain".to_string(),
                ));
            }
            if self.revoked_jtis.contains(parent_jti) {
                return Err(RegistryError::DelegationChainBroken(format!(
                    "parent grant of {current} revoked"
                )));
            }
            match self.principals.get(parent_principal) {
                Some(r) if r.status == PrincipalStatus::Active => {}
                _ => {
                    return Err(RegistryError::DelegationChainBroken(format!(
                        "parent principal {parent_principal} inactive or unknown"
                    )))
                }
            }
            current = parent_jti.clone();
        }
        Err(RegistryError::DelegationChainBroken(format!(
            "delegation chain deeper than {MAX_DELEGATION_DEPTH}"
        )))
    }

    /// Delegate a narrowed grant from a verified parent grant to a
    /// registered child principal (row 61). Ceilings only narrow:
    /// child capabilities must fit inside both the parent grant's
    /// capabilities and the child's registered ceiling, the child
    /// lifetime must not exceed the parent's remaining lifetime, and
    /// the audience must not widen. The edge is recorded so parent
    /// revocation kills the child at verification time.
    pub fn delegate(
        &mut self,
        parent_token: &str,
        child: &PrincipalId,
        caps: &[String],
        ttl_secs: u64,
    ) -> Result<String, RegistryError> {
        check_ttl(ttl_secs)?;
        let parent = self.verify_grant(parent_token)?;
        // Wave90: refuse minting a child whose chain would exceed
        // the verification depth instead of minting an unverifiable
        // grant.
        {
            let mut depth = 0usize;
            let mut cur = token_jti(parent_token).ok_or(RegistryError::MalformedToken)?;
            let mut seen: HashSet<String> = HashSet::new();
            while let Some((parent_jti, _)) = self.delegations.get(&cur) {
                if !seen.insert(cur.clone()) {
                    break;
                }
                depth += 1;
                cur = parent_jti.clone();
            }
            if depth >= MAX_DELEGATION_DEPTH {
                return Err(RegistryError::DelegationWidening(format!(
                    "delegation chain already at depth {MAX_DELEGATION_DEPTH}"
                )));
            }
        }
        let parent_jti = token_jti(parent_token).ok_or(RegistryError::MalformedToken)?;
        let parent_exp = token_exp(parent_token).ok_or(RegistryError::MalformedToken)?;
        let now = HostClock.now();
        if ttl_secs > parent_exp.saturating_sub(now) {
            return Err(RegistryError::DelegationWidening(
                "child lifetime exceeds parent remaining lifetime".to_string(),
            ));
        }
        let over: Vec<String> = caps
            .iter()
            .filter(|c| !parent.capabilities.contains(c))
            .cloned()
            .collect();
        if !over.is_empty() {
            return Err(RegistryError::DelegationWidening(format!(
                "capabilities {over:?} not held by parent grant"
            )));
        }
        let record = self.issuance_record(child)?.clone();
        let caps = Self::check_ceiling(&record, caps)?;
        let audience = match (&parent.audience, &record.audience) {
            (Some(p), Some(c)) if p != c => {
                return Err(RegistryError::DelegationWidening(format!(
                    "audience {c} widens parent audience {p}"
                )))
            }
            (Some(p), _) => Some(p.clone()),
            (None, c) => c.clone(),
        };
        let token = match &audience {
            Some(aud) => self
                .authority
                .issue_scoped(child.as_str(), aud, caps, ttl_secs),
            None => self.authority.issue(child.as_str(), caps, ttl_secs),
        };
        let child_jti = token_jti(&token).ok_or(RegistryError::MalformedToken)?;
        self.delegations
            .insert(child_jti, (parent_jti, parent.caller));
        Ok(token)
    }
}

/// Extract the jti from a grant token's payload. Callers must only trust
/// the result for tokens that have passed GrantAuthority verification.
fn token_exp(token: &str) -> Option<u64> {
    let (payload_hex, _) = token.split_once('.')?;
    let payload_bytes = hex::decode(payload_hex).ok()?;
    let payload: serde_json::Value = serde_json::from_slice(&payload_bytes).ok()?;
    payload.get("exp")?.as_u64()
}

fn token_jti(token: &str) -> Option<String> {
    let (payload_hex, _) = token.split_once('.')?;
    let payload_bytes = hex::decode(payload_hex).ok()?;
    let payload: serde_json::Value = serde_json::from_slice(&payload_bytes).ok()?;
    payload.get("jti")?.as_str().map(|s| s.to_string())
}

// ---------------------------------------------------------------------------
// HostConfig — the ONLY entry for A01–A05 values
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum HostError {
    Registry(RegistryError),
    /// The named environment variable is not set.
    MissingEnvKey(String),
    /// The environment variable is set but is not 64 hex characters.
    MalformedEnvKey(String),
    /// The keystore could not sign the derivation message.
    Keystore(String),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::Registry(e) => write!(f, "{e}"),
            HostError::MissingEnvKey(v) => {
                write!(f, "environment variable {} is not set", bounded(v))
            }
            HostError::MalformedEnvKey(v) => {
                write!(
                    f,
                    "environment variable {} is not a 64-char hex key",
                    bounded(v)
                )
            }
            HostError::Keystore(e) => write!(f, "keystore: {e}"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<RegistryError> for HostError {
    fn from(e: RegistryError) -> Self {
        HostError::Registry(e)
    }
}

/// Everything the kernel used to be told by the run, re-homed to the host.
/// There is deliberately no `Deserialize` impl and no constructor that
/// accepts run/scenario data: a `HostConfig` can only be built by the
/// `with_key` / `generate` / `from_env` / `from_keystore` constructors
/// below, all of which run on the host side.
pub struct HostConfig {
    /// A01: packet/HMAC secret material, as a keystore-style handle. The
    /// bytes live inside the registry's GrantAuthority; never serialized
    /// into scenario or report output.
    pub secret: HostSecret,
    /// A02 + A07: the operator principal, as registered in the registry.
    pub operator: PrincipalId,
    /// A04: resource policy — in production a signed litebox manifest.
    pub resource_policy: ResourcePolicyRef,
    /// A05: promotion authority is a grant capability, not a run field.
    pub promotion_capability: CapabilityRef,
    /// A15: the host is the clock.
    pub clock: HostClock,
    registry: PrincipalRegistry,
}

/// Debug shows handles and references only — the grant key lives inside
/// the registry's GrantAuthority and is never printable.
impl std::fmt::Debug for HostConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostConfig")
            .field("secret", &self.secret)
            .field("operator", &self.operator)
            .field("resource_policy", &self.resource_policy)
            .field("promotion_capability", &self.promotion_capability)
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

impl HostConfig {
    fn build(
        authority: GrantAuthority,
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        // Wave124: key_id / policy / capability refs were unvalidated.
        for (what, v) in [
            ("key_id", key_id),
            ("resource_policy", resource_policy.0.as_str()),
            ("promotion_capability", promotion_capability.0.as_str()),
        ] {
            if !canonical_identity(v) {
                return Err(RegistryError::InvalidRegistration(format!(
                    "{what} must be canonical"
                ))
                .into());
            }
        }
        let mut registry = PrincipalRegistry::new(authority);
        for spec in principals {
            registry.register(spec.clone())?;
        }
        let operator = registry
            .principal(operator)
            .ok_or_else(|| RegistryError::UnknownPrincipal(operator.to_string()))?;
        Ok(HostConfig {
            secret: HostSecret {
                key_id: key_id.to_string(),
            },
            operator,
            resource_policy,
            promotion_capability,
            clock: HostClock,
            registry,
        })
    }

    /// Construct from an explicit 256-bit key (operator-provided, e.g. from
    /// a secrets manager — mirrors `GrantAuthority::with_key`). Host-side
    /// only: the caller is the host.
    pub fn with_key(
        key: [u8; 32],
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        // Wave124: an all-zero grant key seals forgeable tokens.
        if key == [0u8; 32] {
            return Err(RegistryError::InvalidRegistration(
                "grant key must not be all zero".into(),
            )
            .into());
        }
        Self::build(
            GrantAuthority::with_key(key),
            key_id,
            operator,
            principals,
            resource_policy,
            promotion_capability,
        )
    }

    /// Construct with a fresh 256-bit key from the OS CSPRNG
    /// (`GrantAuthority::new`, fail-closed without randomness).
    pub fn generate(
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        Self::build(
            GrantAuthority::new(),
            key_id,
            operator,
            principals,
            resource_policy,
            promotion_capability,
        )
    }

    /// Construct from the default grant-key environment variable
    /// ([`GRANT_KEY_ENV`]).
    pub fn from_env(
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        Self::from_env_var(
            GRANT_KEY_ENV,
            key_id,
            operator,
            principals,
            resource_policy,
            promotion_capability,
        )
    }

    /// Construct from a named environment variable holding the grant key
    /// as 64 hex characters. The variable is read on the host, at
    /// construction time only.
    pub fn from_env_var(
        var: &str,
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        let raw = std::env::var(var).map_err(|_| HostError::MissingEnvKey(var.to_string()))?;
        // Wave124: canonical key spelling only — exactly 64 lowercase
        // hex chars, no padding (zero is refused in with_key).
        if raw.len() != 64
            || !raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(HostError::MalformedEnvKey(var.to_string()));
        }
        let bytes = hex::decode(&raw).map_err(|_| HostError::MalformedEnvKey(var.to_string()))?;
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| HostError::MalformedEnvKey(var.to_string()))?;
        Self::with_key(
            key,
            key_id,
            operator,
            principals,
            resource_policy,
            promotion_capability,
        )
    }

    /// Construct from the estate keystore: the grant key is derived from a
    /// keystore signature over a domain-separation message (see
    /// [`GRANT_KEY_DERIVATION_MSG`]), so it is stable across restarts and
    /// the keystore's secret bytes never cross this API.
    pub fn from_keystore(
        keystore: &Keystore,
        role: KeyRole,
        key_id: &str,
        operator: &str,
        principals: &[PrincipalSpec],
        resource_policy: ResourcePolicyRef,
        promotion_capability: CapabilityRef,
    ) -> Result<Self, HostError> {
        let signature = keystore
            .sign(role, GRANT_KEY_DERIVATION_MSG)
            .map_err(|e| HostError::Keystore(e.to_string()))?;
        let mut hasher = Sha256::new();
        hasher.update(GRANT_KEY_DERIVATION_MSG);
        hasher.update(signature.to_bytes());
        let key: [u8; 32] = hasher.finalize().into();
        Self::with_key(
            key,
            key_id,
            operator,
            principals,
            resource_policy,
            promotion_capability,
        )
    }

    pub fn registry(&self) -> &PrincipalRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut PrincipalRegistry {
        &mut self.registry
    }

    /// Issue a grant to a registered principal (delegates to the registry).
    pub fn issue_grant(
        &self,
        id: &PrincipalId,
        caps: &[String],
        ttl_secs: u64,
    ) -> Result<String, RegistryError> {
        self.registry.issue_grant(id, caps, ttl_secs)
    }

    /// Verify a grant token (delegates to the registry).
    pub fn verify_grant(&mut self, token: &str) -> Result<VerifiedGrant, RegistryError> {
        self.registry.verify_grant(token)
    }

    /// Delegate a narrowed grant (delegates to the registry).
    pub fn delegate(
        &mut self,
        parent_token: &str,
        child: &PrincipalId,
        caps: &[String],
        ttl_secs: u64,
    ) -> Result<String, RegistryError> {
        self.registry.delegate(parent_token, child, caps, ttl_secs)
    }
}

// ---------------------------------------------------------------------------
// Run side — work only, never authority
// ---------------------------------------------------------------------------

/// The scenario-side contract after the boundary exists: a scenario may
/// describe WORK (brief, constraints, operation, claim) and nothing else.
/// Any authority-shaped field in a scenario is a schema error
/// (`deny_unknown_fields`), not a value that gets ignored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScenarioWork {
    pub brief_markdown: String,
    pub constraint_log: serde_json::Value,
    pub operation: OperationDescriptor,
    pub claim_text: String,
}

/// A19: operation descriptors are typed values, hashed via canonical typed
/// encoding by the consumer — never delimiter-formatted strings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OperationDescriptor {
    pub kind: OpKind,
    pub path: String,
    pub content_sha256: String,
}

// Wave124: deserialization validates bounds/canonical text. Before,
// unbounded brief/claim/constraint_log and invisible-only or
// bidi-bearing claim/path text entered as honest work. The digest
// shape stays the consumer's check (guardwire AdmissionError).
fn valid_work_text(s: &str, single_line: bool) -> bool {
    s.chars().count() <= 100_000
        && s.chars()
            .any(|c| !c.is_whitespace() && !is_invisible_format(c) && !c.is_control())
        && (!single_line || !s.chars().any(|c| c.is_control() || is_invisible_format(c)))
}
fn valid_constraint_log(v: &serde_json::Value) -> bool {
    // Iterative budget: total string chars + nodes, depth-capped.
    let mut budget = 1_000_000usize;
    let mut stack: Vec<(&serde_json::Value, usize)> = vec![(v, 0)];
    while let Some((cur, depth)) = stack.pop() {
        if depth > 64 || budget == 0 {
            return false;
        }
        budget -= 1;
        match cur {
            serde_json::Value::String(s) => {
                let n = s.chars().count();
                if n > budget {
                    return false;
                }
                budget -= n;
            }
            serde_json::Value::Array(a) => {
                for x in a {
                    stack.push((x, depth + 1));
                }
            }
            serde_json::Value::Object(o) => {
                for (k, x) in o {
                    let n = k.chars().count();
                    if n > budget {
                        return false;
                    }
                    budget -= n;
                    stack.push((x, depth + 1));
                }
            }
            _ => {}
        }
    }
    true
}
impl<'de> Deserialize<'de> for OperationDescriptor {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            kind: OpKind,
            path: String,
            content_sha256: String,
        }
        let raw = Raw::deserialize(d)?;
        if raw.path.trim() != raw.path
            || raw.path.is_empty()
            || raw.path.chars().count() > 4096
            || raw
                .path
                .chars()
                .any(|c| c.is_control() || is_invisible_format(c))
        {
            return Err(serde::de::Error::custom("operation path must be canonical"));
        }
        Ok(OperationDescriptor {
            kind: raw.kind,
            path: raw.path,
            content_sha256: raw.content_sha256,
        })
    }
}
impl<'de> Deserialize<'de> for ScenarioWork {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            brief_markdown: String,
            constraint_log: serde_json::Value,
            operation: OperationDescriptor,
            claim_text: String,
        }
        let raw = Raw::deserialize(d)?;
        if !valid_work_text(&raw.brief_markdown, false) {
            return Err(serde::de::Error::custom(
                "brief_markdown must be visible text <=100000 chars",
            ));
        }
        if !valid_work_text(&raw.claim_text, true) {
            return Err(serde::de::Error::custom(
                "claim_text must be canonical visible text <=100000 chars",
            ));
        }
        if !valid_constraint_log(&raw.constraint_log) {
            return Err(serde::de::Error::custom("constraint_log exceeds budget"));
        }
        Ok(ScenarioWork {
            brief_markdown: raw.brief_markdown,
            constraint_log: raw.constraint_log,
            operation: raw.operation,
            claim_text: raw.claim_text,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    Read,
    ReceiptWrite,
    Call,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, caps: &[&str]) -> PrincipalSpec {
        PrincipalSpec {
            name: name.to_string(),
            display_name: format!("{name} (test)"),
            max_capabilities: caps.iter().map(|c| c.to_string()).collect(),
            audience: None,
        }
    }

    fn config() -> HostConfig {
        HostConfig::with_key(
            [7u8; 32],
            "test-key-1",
            "operator",
            &[
                spec("operator", &["packet.mint", "promote", "ledger.write"]),
                spec("worker", &["ledger.write"]),
            ],
            ResourcePolicyRef("manifest:test".to_string()),
            CapabilityRef("grant:promotion".to_string()),
        )
        .unwrap()
    }

    #[test]
    fn unknown_principal_cannot_obtain_a_grant() {
        let cfg = config();
        // A PrincipalId minted by a DIFFERENT registry (a foreign host's
        // "mallory") means nothing here.
        let mut foreign = PrincipalRegistry::new(GrantAuthority::with_key([9u8; 32]));
        let mallory = foreign
            .register(spec("mallory", &["ledger.write"]))
            .unwrap();
        let err = cfg.issue_grant(&mallory, &["ledger.write".to_string()], 300);
        assert_eq!(
            err.unwrap_err(),
            RegistryError::UnknownPrincipal("mallory".to_string())
        );
        // And a name that was never registered has no id to present at all.
        assert!(cfg.registry().principal("mallory").is_none());
    }

    #[test]
    fn registered_principal_grant_verifies() {
        let mut cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        let token = cfg
            .issue_grant(&worker, &["ledger.write".to_string()], 300)
            .unwrap();
        let verified = cfg.verify_grant(&token).unwrap();
        assert_eq!(verified.caller, "worker");
        assert_eq!(verified.capabilities, vec!["ledger.write".to_string()]);
        assert_eq!(verified.audience, None);
    }

    #[test]
    fn expired_grant_fails() {
        let mut cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        // ttl 0 => exp == now => expired at verification.
        let token = cfg
            .issue_grant(&worker, &["ledger.write".to_string()], 0)
            .unwrap();
        let err = cfg.verify_grant(&token).unwrap_err();
        assert_eq!(err, RegistryError::Grant(GrantErrorKind::Expired));
    }

    #[test]
    fn capability_escalation_beyond_ceiling_denied() {
        let cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        let err = cfg.issue_grant(
            &worker,
            &["ledger.write".to_string(), "promote".to_string()],
            300,
        );
        assert_eq!(
            err.unwrap_err(),
            RegistryError::CapabilityEscalation {
                principal: "worker".to_string(),
                requested: vec!["promote".to_string()],
            }
        );
    }

    #[test]
    fn revoked_principal_grants_fail_verification() {
        let mut cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        let token = cfg
            .issue_grant(&worker, &["ledger.write".to_string()], 300)
            .unwrap();
        assert!(cfg.verify_grant(&token).is_ok());
        cfg.registry_mut().revoke_principal(&worker).unwrap();
        // Still unexpired and well-signed — but the principal is revoked.
        let err = cfg.verify_grant(&token).unwrap_err();
        assert_eq!(err, RegistryError::PrincipalRevoked("worker".to_string()));
        // And no new grants issue to a revoked principal.
        let err = cfg.issue_grant(&worker, &["ledger.write".to_string()], 300);
        assert_eq!(
            err.unwrap_err(),
            RegistryError::PrincipalRevoked("worker".to_string())
        );
    }

    #[test]
    fn revoked_jti_fails_verification() {
        let mut cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        let token = cfg
            .issue_grant(&worker, &["ledger.write".to_string()], 300)
            .unwrap();
        let jti = token_jti(&token).unwrap();
        cfg.registry_mut().revoke_grant(&jti);
        let err = cfg.verify_grant(&token).unwrap_err();
        assert_eq!(err, RegistryError::GrantRevoked);
    }

    #[test]
    fn single_use_grant_replay_denied() {
        let mut cfg = config();
        let worker = cfg.registry().principal("worker").unwrap();
        let token = cfg
            .registry()
            .issue_single_use_grant(&worker, &["ledger.write".to_string()], 300)
            .unwrap();
        assert!(cfg.verify_grant(&token).is_ok());
        let err = cfg.verify_grant(&token).unwrap_err();
        assert_eq!(err, RegistryError::Grant(GrantErrorKind::Replayed));
    }

    #[test]
    fn audience_bound_principal_gets_scoped_grants() {
        let mut scoped_spec = spec("scoped-worker", &["ledger.write"]);
        scoped_spec.audience = Some("gw".to_string());
        let mut cfg = HostConfig::with_key(
            [3u8; 32],
            "test-key-2",
            "operator",
            &[spec("operator", &["promote"]), scoped_spec],
            ResourcePolicyRef("manifest:test".to_string()),
            CapabilityRef("grant:promotion".to_string()),
        )
        .unwrap();
        let worker = cfg.registry().principal("scoped-worker").unwrap();
        let token = cfg
            .issue_grant(&worker, &["ledger.write".to_string()], 300)
            .unwrap();
        let verified = cfg.verify_grant(&token).unwrap();
        assert_eq!(verified.audience.as_deref(), Some("gw"));
    }

    /// Row 61: delegation narrows only; parent revocation kills child.
    #[test]
    fn delegation_narrows_and_parent_revocation_kills_child() {
        let mut cfg = config();
        let operator = cfg.registry().principal("operator").unwrap();
        let worker = cfg.registry().principal("worker").unwrap();
        let parent = cfg
            .issue_grant(
                &operator,
                &["ledger.write".to_string(), "promote".to_string()],
                300,
            )
            .unwrap();
        // Narrowed child verifies with only the delegated capability.
        let child = cfg
            .delegate(&parent, &worker, &["ledger.write".to_string()], 60)
            .unwrap();
        let verified = cfg.verify_grant(&child).unwrap();
        assert_eq!(verified.caller, "worker");
        assert_eq!(verified.capabilities, vec!["ledger.write".to_string()]);
        // Widening attempts refuse: capability parent lacks, lifetime
        // beyond parent, capability beyond child ceiling.
        assert!(matches!(
            cfg.delegate(&parent, &worker, &["packet.mint".to_string()], 60),
            Err(RegistryError::DelegationWidening(_))
        ));
        assert!(matches!(
            cfg.delegate(&parent, &worker, &["ledger.write".to_string()], 10_000),
            Err(RegistryError::DelegationWidening(_))
        ));
        assert!(matches!(
            cfg.delegate(&parent, &worker, &["promote".to_string()], 60),
            Err(RegistryError::CapabilityEscalation { .. })
        ));
        // Revoking the parent grant breaks the child's chain.
        let parent_jti = token_jti(&parent).unwrap();
        cfg.registry_mut().revoke_grant(&parent_jti);
        assert!(matches!(
            cfg.verify_grant(&child),
            Err(RegistryError::DelegationChainBroken(_))
        ));
    }

    #[test]
    fn delegation_parent_principal_revocation_kills_child() {
        let mut cfg = config();
        let operator = cfg.registry().principal("operator").unwrap();
        let worker = cfg.registry().principal("worker").unwrap();
        let parent = cfg
            .issue_grant(&operator, &["ledger.write".to_string()], 300)
            .unwrap();
        let child = cfg
            .delegate(&parent, &worker, &["ledger.write".to_string()], 60)
            .unwrap();
        assert!(cfg.verify_grant(&child).is_ok());
        cfg.registry_mut().revoke_principal(&operator).unwrap();
        assert!(matches!(
            cfg.verify_grant(&child),
            Err(RegistryError::DelegationChainBroken(_))
        ));
        // Forged/unknown parent token cannot delegate at all.
        assert!(cfg
            .delegate("00.00", &worker, &["ledger.write".to_string()], 60)
            .is_err());
    }

    #[test]
    fn operator_must_be_registered() {
        let err = HostConfig::with_key(
            [1u8; 32],
            "k",
            "ghost",
            &[spec("operator", &["promote"])],
            ResourcePolicyRef("m".to_string()),
            CapabilityRef("c".to_string()),
        );
        assert_eq!(err.unwrap_err().to_string(), "unknown principal: ghost");
    }

    #[test]
    fn duplicate_registration_rejected() {
        let mut registry = PrincipalRegistry::new(GrantAuthority::with_key([5u8; 32]));
        registry.register(spec("operator", &[])).unwrap();
        let err = registry.register(spec("operator", &[])).unwrap_err();
        assert_eq!(
            err,
            RegistryError::DuplicatePrincipal("operator".to_string())
        );
    }

    #[test]
    fn keystore_derived_config_issues_verifiable_grants() {
        let keystore = Keystore::create("test passphrase").unwrap();
        let mut cfg = HostConfig::from_keystore(
            &keystore,
            KeyRole::Master,
            "ks-master-1",
            "operator",
            &[spec("operator", &["promote", "packet.mint"])],
            ResourcePolicyRef("manifest:test".to_string()),
            CapabilityRef("grant:promotion".to_string()),
        )
        .unwrap();
        let operator = cfg.operator.clone();
        let token = cfg
            .issue_grant(&operator, &["promote".to_string()], 300)
            .unwrap();
        assert_eq!(cfg.verify_grant(&token).unwrap().caller, "operator");

        // Deterministic derivation: a second config built from the same
        // keystore verifies the first config's grants (restart survival).
        let mut cfg2 = HostConfig::from_keystore(
            &keystore,
            KeyRole::Master,
            "ks-master-1",
            "operator",
            &[spec("operator", &["promote", "packet.mint"])],
            ResourcePolicyRef("manifest:test".to_string()),
            CapabilityRef("grant:promotion".to_string()),
        )
        .unwrap();
        assert!(cfg2.verify_grant(&token).is_ok());
    }

    #[test]
    fn env_config_issues_verifiable_grants() {
        const VAR: &str = "HOST_BOUNDARY_TEST_KEY_HEX_2_1";
        std::env::set_var(VAR, "ab".repeat(32));
        let mut cfg = HostConfig::from_env_var(
            VAR,
            "env-key-1",
            "operator",
            &[spec("operator", &["promote"])],
            ResourcePolicyRef("manifest:test".to_string()),
            CapabilityRef("grant:promotion".to_string()),
        )
        .unwrap();
        std::env::remove_var(VAR);
        let operator = cfg.operator.clone();
        let token = cfg
            .issue_grant(&operator, &["promote".to_string()], 300)
            .unwrap();
        assert!(cfg.verify_grant(&token).is_ok());

        // Missing variable is a construction error, not a silent default.
        let err = HostConfig::from_env_var(
            "HOST_BOUNDARY_TEST_KEY_DEFINITELY_UNSET",
            "k",
            "operator",
            &[spec("operator", &[])],
            ResourcePolicyRef("m".to_string()),
            CapabilityRef("c".to_string()),
        );
        assert!(matches!(err, Err(HostError::MissingEnvKey(_))));
    }

    #[test]
    fn scenario_work_carries_no_authority_fields() {
        let work = ScenarioWork {
            brief_markdown: "do the thing".to_string(),
            constraint_log: serde_json::json!({"version": 1}),
            operation: OperationDescriptor {
                kind: OpKind::ReceiptWrite,
                path: "/data/out/report.json".to_string(),
                content_sha256: "00".repeat(32),
            },
            claim_text: "the thing is done".to_string(),
        };
        // Exactly four fields, none authority-shaped.
        let value = serde_json::to_value(&work).unwrap();
        // Sorted: the claim is the field SET. Map iteration order
        // depends on serde_json's preserve_order feature, which any
        // crate in a composed build can enable (unification).
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(|k| k.as_str())
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "brief_markdown",
                "claim_text",
                "constraint_log",
                "operation"
            ]
        );
        for forbidden in [
            "secret",
            "host_secret",
            "operator",
            "authority",
            "grant",
            "promotion_capability",
            "resource_policy",
        ] {
            assert!(
                !keys.contains(&forbidden),
                "field {forbidden} leaked into ScenarioWork"
            );
        }
        // Authority-shaped fields in run data are schema errors, not values.
        for smuggled in [
            serde_json::json!({
                "brief_markdown": "x", "constraint_log": null,
                "operation": {"kind": "Read", "path": "/x", "content_sha256": "00"},
                "claim_text": "y", "host_secret": "deadbeef"
            }),
            serde_json::json!({
                "brief_markdown": "x", "constraint_log": null,
                "operation": {"kind": "Read", "path": "/x", "content_sha256": "00"},
                "claim_text": "y", "operator": "mallory"
            }),
            serde_json::json!({
                "brief_markdown": "x", "constraint_log": null,
                "operation": {"kind": "Read", "path": "/x", "content_sha256": "00", "authority": "Operator"},
                "claim_text": "y"
            }),
        ] {
            assert!(
                serde_json::from_value::<ScenarioWork>(smuggled).is_err(),
                "authority-shaped field must be a schema error"
            );
        }
        // And the honest shape round-trips.
        let parsed: ScenarioWork = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, work);
    }
}
