//! Claim state machine. UNKNOWN -> ASSERTED -> VERIFIED | FAILED.
//! There is no transition UNKNOWN -> VERIFIED without a verification event.
//! Current state is computed from history; history is never rewritten.
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const DIMS: [&str; 3] = ["implemented", "deployed", "proven"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DimState {
    Unknown,
    Asserted,
    Verified,
    Failed,
}

impl DimState {
    pub fn as_str(&self) -> &'static str {
        match self {
            DimState::Unknown => "UNKNOWN",
            DimState::Asserted => "ASSERTED",
            DimState::Verified => "VERIFIED",
            DimState::Failed => "FAILED",
        }
    }
    pub fn lower(&self) -> &'static str {
        match self {
            DimState::Unknown => "unknown",
            DimState::Asserted => "asserted",
            DimState::Verified => "verified",
            DimState::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Claim {
    pub id: String,
    pub subject: String,
    pub text: String,
    pub dims: BTreeMap<String, DimState>,
    /// last verification event per dim (for evidence display)
    pub last_verification: BTreeMap<String, Map<String, Value>>,
}

impl Claim {
    pub fn overall(&self) -> &'static str {
        let all_v = DIMS.iter().all(|d| self.dims[*d] == DimState::Verified);
        if all_v {
            return "SHIPPED";
        }
        let any_f = DIMS.iter().any(|d| self.dims[*d] == DimState::Failed);
        if any_f {
            return "BROKEN";
        }
        "NOT SHIPPED"
    }
}

/// Fold the ledger into claims. Enforces: no orphan evidence (I4),
/// claim identity is append-once (a second claim record with the same id —
/// identical or not — is a replay/foreign-insert and fails the fold),
/// valid dimensions, and the UNKNOWN -> ASSERTED -> VERIFIED|FAILED path
/// (I5: no UNKNOWN -> VERIFIED skip; the verification event is the path).
pub fn fold(entries: &[Map<String, Value>]) -> Result<BTreeMap<String, Claim>, String> {
    let mut claims: BTreeMap<String, Claim> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        let kind = e.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "claim" => {
                let id = str_field(e, "id", ln)?;
                let text = str_field(e, "text", ln)?;
                if let Some(c) = claims.get(&id) {
                    if c.text != text {
                        return Err(format!(
                            "line {}: claim {} text changed (immutable); open a new claim",
                            ln, id
                        ));
                    }
                    return Err(format!(
                        "line {}: duplicate claim identity {:?} — claim records are append-once; a repeat is a replay or foreign insert",
                        ln, id
                    ));
                }
                let mut dims = BTreeMap::new();
                for d in DIMS {
                    dims.insert(d.to_string(), DimState::Unknown);
                }
                claims.insert(
                    id.clone(),
                    Claim {
                        id: id.clone(),
                        subject: e
                            .get("subject")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .into(),
                        text,
                        dims,
                        last_verification: BTreeMap::new(),
                    },
                );
            }
            "assertion" => {
                let cid = str_field(e, "claim_id", ln)?;
                let dim = str_field(e, "state", ln)?;
                if !DIMS.contains(&dim.as_str()) {
                    return Err(format!("line {}: invalid dimension {:?}", ln, dim));
                }
                let c = claims.get_mut(&cid).ok_or_else(|| {
                    format!("line {}: orphan assertion for unknown claim {}", ln, cid)
                })?;
                // assertion only moves UNKNOWN -> ASSERTED; never overwrites VERIFIED/FAILED
                if c.dims[&dim] == DimState::Unknown {
                    c.dims.insert(dim, DimState::Asserted);
                }
            }
            "verification" => {
                let cid = str_field(e, "claim_id", ln)?;
                let dim = str_field(e, "state", ln)?;
                if !DIMS.contains(&dim.as_str()) {
                    return Err(format!("line {}: invalid dimension {:?}", ln, dim));
                }
                let result = str_field(e, "result", ln)?;
                let c = claims.get_mut(&cid).ok_or_else(|| {
                    format!("line {}: orphan verification for unknown claim {}", ln, cid)
                })?;
                // I5: VERIFIED requires a successful verification event.
                // There is no UNKNOWN -> VERIFIED skip: the event itself is the path.
                match result.as_str() {
                    "pass" => {
                        c.dims.insert(dim.clone(), DimState::Verified);
                    }
                    "fail" | "error" | "timeout" => {
                        c.dims.insert(dim.clone(), DimState::Failed);
                    }
                    _ => return Err(format!("line {}: invalid result {:?}", ln, result)),
                }
                c.last_verification.insert(dim, e.clone());
            }
            "checkpoint" => {
                // handled by audit; no state effect
            }
            "repair" => {
                // explicit, recorded tail amputation; no state effect
            }
            other => {
                return Err(format!("line {}: unknown record kind {:?}", ln, other));
            }
        }
    }
    Ok(claims)
}

fn str_field(e: &Map<String, Value>, k: &str, ln: usize) -> Result<String, String> {
    e.get(k)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("line {}: missing required field {:?}", ln, k))
}
