//! Production implementations for the row-9 extension seams
//! (night lane V): file-backed [`RoleStateOracle`] and
//! [`GovernAuthorizer`], wired by the composition root when the
//! operator configures them (`ORGANELLE_ROLE_STATE_FILE` /
//! `ORGANELLE_GOVERN_POLICY_FILE`).
//!
//! Honest scope: these read LIVE local operator state — the file is
//! re-read on every call, so revocation/role/policy changes take
//! effect on the next dispatch, closing the Phase-0 TOCTOU window
//! for a single-host deployment. They are NOT the Exchange D1
//! lease store and NOT Exchange `govern()` (still unreachable from
//! this synchronous host, GAP F4-G1/G2 residual): no Exchange
//! semantics are claimed. What they replace is "no production
//! implementation at all" with a real, fail-closed, operator-owned
//! authority. Malformed/missing/oversized state is an error, and
//! the dispatcher fail-closes on oracle/govern errors.
//!
//! Role-state file (version 1):
//! ```json
//! {"version":1,"callers":{"alice":{"roles":["operator"],
//!   "revoked":false,"allow":["th.sha256","tc.*"],"deny":[]}}}
//! ```
//! Unknown caller = deny. `revoked` = deny. `deny` wins over
//! `allow`. Non-empty `allow` must match `codon.op`, `codon.*`, or
//! `*`; empty `allow` permits any non-denied op.
//!
//! Govern policy file (version 1):
//! ```json
//! {"version":1,"allow_capabilities":["th.sha256"],
//!  "deny_capabilities":[],"deny_callers":[],
//!  "allowed_data_classes":["public"],"max_spend_authority":0}
//! ```
//! Gates, in order: caller-denied, capability-denied,
//! capability-not-allowed (non-empty allow list), data-class,
//! spend. Deny names the gate, mirroring `govern()`'s contract.

use crate::{
    GovernAuthorizer, GovernDecision, GovernError, GovernSpec, OracleError, RoleStateDecision,
    RoleStateOracle, RoleStateQuery,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

const MAX_STATE_BYTES: u64 = 1 << 20;

fn read_state(path: &PathBuf) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > MAX_STATE_BYTES {
        return Err(format!(
            "{}: state file {} bytes exceeds {MAX_STATE_BYTES} cap",
            path.display(),
            meta.len()
        ));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn matches(patterns: &[String], codon: &str, op: &str) -> bool {
    let target = format!("{codon}.{op}");
    patterns
        .iter()
        .any(|p| p == "*" || p == &target || p.strip_suffix(".*") == Some(codon))
}

// ---------------------------------------------------------------------------
// Role/state oracle
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RoleStateFile {
    version: u32,
    #[serde(default)]
    callers: BTreeMap<String, CallerState>,
}

#[derive(Debug, Deserialize)]
struct CallerState {
    #[serde(default)]
    #[allow(dead_code)]
    roles: Vec<String>,
    #[serde(default)]
    revoked: bool,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    deny: Vec<String>,
}

/// Production [`RoleStateOracle`]: live local operator state file,
/// re-read per call (revocation is effective next dispatch).
pub struct FileRoleStateOracle {
    path: PathBuf,
}

impl FileRoleStateOracle {
    /// Validate the file parses now (startup refusal on malformed
    /// operator state); per-call reads still fail closed later.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, String> {
        let oracle = FileRoleStateOracle { path: path.into() };
        oracle.load()?;
        Ok(oracle)
    }

    fn load(&self) -> Result<RoleStateFile, String> {
        let text = read_state(&self.path)?;
        let file: RoleStateFile =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.path.display()))?;
        if file.version != 1 {
            return Err(format!(
                "{}: unsupported role-state version {} (want 1)",
                self.path.display(),
                file.version
            ));
        }
        Ok(file)
    }
}

impl RoleStateOracle for FileRoleStateOracle {
    fn live_state(&self, query: &RoleStateQuery) -> Result<RoleStateDecision, OracleError> {
        let file = self.load().map_err(OracleError)?;
        let Some(caller) = file.callers.get(&query.caller) else {
            return Ok(RoleStateDecision::Deny {
                reason: format!("caller {:?} not in live role state", query.caller),
            });
        };
        if caller.revoked {
            return Ok(RoleStateDecision::Deny {
                reason: format!("caller {:?} revoked in live role state", query.caller),
            });
        }
        if matches(&caller.deny, &query.codon, &query.op) {
            return Ok(RoleStateDecision::Deny {
                reason: format!(
                    "{}.{} denied for caller {:?} in live role state",
                    query.codon, query.op, query.caller
                ),
            });
        }
        if !caller.allow.is_empty() && !matches(&caller.allow, &query.codon, &query.op) {
            return Ok(RoleStateDecision::Deny {
                reason: format!(
                    "{}.{} not in allow list for caller {:?}",
                    query.codon, query.op, query.caller
                ),
            });
        }
        Ok(RoleStateDecision::Allow)
    }

    fn name(&self) -> &'static str {
        "file-role-state (live local operator state; not Exchange D1)"
    }
}

// ---------------------------------------------------------------------------
// Govern authorizer
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GovernPolicyFile {
    version: u32,
    #[serde(default)]
    allow_capabilities: Vec<String>,
    #[serde(default)]
    deny_capabilities: Vec<String>,
    #[serde(default)]
    deny_callers: Vec<String>,
    #[serde(default = "default_data_classes")]
    allowed_data_classes: Vec<String>,
    #[serde(default)]
    max_spend_authority: u64,
}

fn default_data_classes() -> Vec<String> {
    vec!["public".to_string()]
}

/// Production [`GovernAuthorizer`]: deterministic local policy
/// gates over the exact job spec `GovernSpec::to_job_spec`
/// renders for Exchange `govern()`. Re-read per call.
pub struct FileGovernAuthorizer {
    path: PathBuf,
}

impl FileGovernAuthorizer {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, String> {
        let govern = FileGovernAuthorizer { path: path.into() };
        govern.load()?;
        Ok(govern)
    }

    fn load(&self) -> Result<GovernPolicyFile, String> {
        let text = read_state(&self.path)?;
        let file: GovernPolicyFile =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.path.display()))?;
        if file.version != 1 {
            return Err(format!(
                "{}: unsupported govern policy version {} (want 1)",
                self.path.display(),
                file.version
            ));
        }
        Ok(file)
    }
}

impl GovernAuthorizer for FileGovernAuthorizer {
    fn authorize(&self, spec: &GovernSpec) -> Result<GovernDecision, GovernError> {
        let policy = self.load().map_err(GovernError)?;
        let job = spec.to_job_spec();
        let capability = job["capability"].as_str().unwrap_or_default().to_string();
        let deny = |gate: &str, reason: String| {
            Ok(GovernDecision::Deny {
                gate: gate.to_string(),
                reason,
            })
        };
        if policy.deny_callers.iter().any(|c| c == &spec.caller) {
            return deny(
                "caller-denied",
                format!("caller {:?} denied by policy", spec.caller),
            );
        }
        // Capability patterns match codon.op form; the job capability
        // is the op's required capability or codon.op fallback.
        if matches(&policy.deny_capabilities, &spec.codon, &spec.op)
            || policy.deny_capabilities.iter().any(|c| c == &capability)
        {
            return deny(
                "capability-denied",
                format!("capability {capability} denied by policy"),
            );
        }
        if !policy.allow_capabilities.is_empty()
            && !matches(&policy.allow_capabilities, &spec.codon, &spec.op)
            && !policy.allow_capabilities.iter().any(|c| c == &capability)
        {
            return deny(
                "capability-not-allowed",
                format!("capability {capability} not in policy allow list"),
            );
        }
        let data_class = job["data_class"].as_str().unwrap_or_default();
        if !policy.allowed_data_classes.iter().any(|c| c == data_class) {
            return deny(
                "data-class",
                format!("data_class {data_class} not allowed by policy"),
            );
        }
        let spend = job["spend_authority"].as_u64().unwrap_or(0);
        if spend > policy.max_spend_authority {
            return deny(
                "spend",
                format!(
                    "spend_authority {spend} exceeds policy max {}",
                    policy.max_spend_authority
                ),
            );
        }
        Ok(GovernDecision::Allow)
    }

    fn name(&self) -> &'static str {
        "file-govern-policy (deterministic local gates; not Exchange govern())"
    }
}
