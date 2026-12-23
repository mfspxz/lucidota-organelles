//! Pure judge core, ported from the fixed judge in
//! `~/workspace/ontology-fixes-bench/main.rs` (pointer resolution +
//! typed denominator + interval endorsement). The bench's old judge,
//! benches, and roster code are deliberately not ported.
//!
//! Semantics, unchanged from the bench:
//! - Denominator provenance is typed; absence/incompleteness is
//!   `Malformed`, never a default.
//! - Every pointer (artifact, probe) must resolve through the
//!   evidence resolver with kind + scope + subject + witness binding
//!   and unexpired evidence, else `Withheld`.
//! - Endorsement is an interval of width exactly `e_permille`, never
//!   a point score; the lower bound must clear the threshold.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One resolved evidence record. `kind` is the pointer class the
/// record vouches for ("artifact" / "probe").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub kind: String,
    pub scope: String,
    pub subject: String,
    pub witness: String,
    pub expires: u64,
}

/// Typed denominator provenance. Every field is load-bearing: an
/// incomplete denominator is malformed, not assumed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Denominator {
    pub population: u64,
    pub selection: String,
    pub start: u64,
    pub end: u64,
    pub dedup: bool,
    pub excluded_strata: String,
    pub leavers_recorded: bool,
    /// Excluded-fraction bound, permille.
    pub e_permille: u32,
    pub expiry: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub artifact: String,
    pub probe: String,
    pub witness: String,
    pub scope: String,
    pub subject: String,
    pub now: u64,
    pub satisfied_permille: u32,
    #[serde(default)]
    pub denominator: Option<Denominator>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Endorsed { lo_permille: u32, hi_permille: u32 },
    Withheld(&'static str),
    Malformed(&'static str),
}

impl Verdict {
    pub fn is_endorsed(&self) -> bool {
        matches!(self, Verdict::Endorsed { .. })
    }
}

/// The evidence-store seam. The judge is useless without a resolver,
/// and who may write evidence, persistence, and revocation are not
/// settled here — this trait makes that boundary explicit instead of
/// hiding a fixture map in production. The default organelle ships
/// an empty store (fail-closed: every pointer withheld
/// `unresolved-pointer`); a provisioned store is supplied by the
/// composing host via `organelle_with_store`.
pub trait EvidenceResolver: Send + Sync {
    fn resolve(&self, pointer: &str) -> Option<Evidence>;
}

/// In-memory resolver for fixtures and tests. Not a production
/// evidence store: no persistence, no write authority, no revocation.
#[derive(Debug, Default, Clone)]
pub struct InMemoryEvidenceStore {
    entries: HashMap<String, Evidence>,
}

impl InMemoryEvidenceStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, pointer: impl Into<String>, evidence: Evidence) -> Option<Evidence> {
        self.entries.insert(pointer.into(), evidence)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl EvidenceResolver for InMemoryEvidenceStore {
    fn resolve(&self, pointer: &str) -> Option<Evidence> {
        self.entries.get(pointer).cloned()
    }
}

fn resolve(
    store: &dyn EvidenceResolver,
    pointer: &str,
    kind: &str,
    c: &Claim,
) -> Result<Evidence, Verdict> {
    let ev = store
        .resolve(pointer)
        .ok_or(Verdict::Withheld("unresolved-pointer"))?;
    if ev.kind != kind {
        return Err(Verdict::Withheld("pointer-kind-mismatch"));
    }
    if ev.scope != c.scope {
        return Err(Verdict::Withheld("scope-mismatch"));
    }
    if ev.subject != c.subject {
        return Err(Verdict::Withheld("subject-mismatch"));
    }
    if ev.witness != c.witness {
        return Err(Verdict::Withheld("witness-mismatch"));
    }
    if ev.expires <= c.now {
        return Err(Verdict::Withheld("evidence-expired"));
    }
    Ok(ev)
}

pub const THRESHOLD_PERMILLE: u32 = 800;

/// The fixed judge. Pure: same store contents + same claim = same
/// verdict, on every transport.
pub fn fixed_judge(store: &dyn EvidenceResolver, c: &Claim) -> Verdict {
    // Denominator provenance is typed; absence/incompleteness is malformed.
    let d = match &c.denominator {
        None => return Verdict::Malformed("denominator-missing"),
        Some(d) => d,
    };
    if d.population == 0 {
        return Verdict::Malformed("denominator-population-zero");
    }
    if d.selection.is_empty() {
        return Verdict::Malformed("denominator-selection-missing");
    }
    if d.end <= d.start {
        return Verdict::Malformed("denominator-interval-invalid");
    }
    if !d.dedup {
        return Verdict::Malformed("denominator-dedup-missing");
    }
    if d.excluded_strata.is_empty() {
        return Verdict::Malformed("denominator-excluded-strata-missing");
    }
    if !d.leavers_recorded {
        return Verdict::Malformed("denominator-leavers-missing");
    }
    if d.e_permille > 1000 {
        return Verdict::Malformed("denominator-e-out-of-range");
    }
    if d.expiry <= c.now {
        return Verdict::Malformed("denominator-expired");
    }
    if c.satisfied_permille > 1000 {
        return Verdict::Malformed("satisfaction-out-of-range");
    }
    // Every pointer class resolves with scope+subject+witness binding.
    if let Err(v) = resolve(store, &c.artifact, "artifact", c) {
        return v;
    }
    if let Err(v) = resolve(store, &c.probe, "probe", c) {
        return v;
    }
    // True satisfaction interval: width exactly e. No point score.
    // Both operands are range-checked above, so this cannot overflow.
    let included = 1000 - d.e_permille;
    let lo = c.satisfied_permille * included / 1000;
    let hi = lo + d.e_permille;
    if lo >= THRESHOLD_PERMILLE {
        Verdict::Endorsed {
            lo_permille: lo,
            hi_permille: hi,
        }
    } else {
        Verdict::Withheld("interval-below-threshold-or-unknown")
    }
}

/// Consumer mapping onto `ontology-core` epistemic states. An
/// endorsement is an interval over a denominator, not a promotion:
/// it stays `Claimed` at most from this judge alone (`Proven`
/// remains the epistemic gate's quorum job). Withheld/malformed is
/// `Unknown`, never `Disproven` — absence of endorsement is not
/// refutation.
pub fn epistemic_state(verdict: &Verdict) -> ontology_core::EpistemicState {
    match verdict {
        Verdict::Endorsed { .. } => ontology_core::EpistemicState::Claimed,
        Verdict::Withheld(_) | Verdict::Malformed(_) => ontology_core::EpistemicState::Unknown,
    }
}
