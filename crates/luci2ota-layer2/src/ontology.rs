//! Layer 2 Ontology Registry — Zero-syscall, exact-match membership.
//!
//! Ships four first-class modes:
//! 1. `Basic10` — Clean default ("Just Works") 10-term starter ontology.
//! 2. `Go50` — Operator's authentic 50-term global ring (`GO_ONTOLOGY_v1_LOCK.md`)
//!    paired with Domain (D-25, <=25 terms) & Client (C-25, <=25 terms) rings
//!    that natively accept `NvidiaAutoOntology` adapters.
//! 3. `NvidiaAutoOntology` — Adapter contract for `NVIDIA/auto-ontology`
//!    (MCP/REST semantic layer drafted from database metadata + certification).
//! 4. `Custom` — User-defined exact term board.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// SHA-256 of the source `GO_ONTOLOGY_v1_LOCK.md` artifact.
pub const GO50_LOCK_SHA256: &str =
    "18e06c3486b507fbeae9f87529f5e5dd1d43c87c9c2f0acdd84f74f1bb740041";

/// Explicit public notice required whenever the experimental GO-50 preset is selected.
pub const GO50_PUBLIC_WARNING: &str =
    "EXPERIMENTAL PERSONAL ONTOLOGY: GO-50 is an idiosyncratic 50-term operator ring \
     (including non-standard terms like LOVE/GLOW/NAUGHTY/NICE) and has NOT been externally \
     standardized. Use Basic10 or NvidiaAutoOntology unless you intentionally want GO-50.";

/// Default 10-term practical ontology for general users ("Just Works").
pub const BASIC10_TERMS: [&str; 10] = [
    "ENTITY",
    "ATTRIBUTE",
    "RELATIONSHIP",
    "EVENT",
    "CLAIM",
    "EVIDENCE",
    "DECISION",
    "MATTER",
    "ACTION",
    "STATE",
];

/// Exact 50 canonical GO-50 terms in LOCK seat order (seats 1–50).
pub const GO50_TERMS: [&str; 50] = [
    "ENTITY",
    "ATTRIBUTE",
    "RELATIONSHIP",
    "FRICTION",
    "LEVERAGE",
    "VISIBILITY",
    "ACTION",
    "EVENT",
    "TIME",
    "PATTERN",
    "HYPOTHESIS",
    "CLAIM",
    "EVIDENCE",
    "IDENTITY",
    "SIGNAL",
    "GLOW",
    "KIND",
    "TOOL",
    "PROCESS",
    "NAUGHTY",
    "NICE",
    "GROUP",
    "OPERATOR",
    "MODE",
    "COMMENT",
    "REALITY",
    "WORKING_REALITY",
    "CONTRADICTION",
    "ANCHOR",
    "NARRATIVE",
    "CONTEXT",
    "FRAME",
    "LOVE",
    "BOUNDARY",
    "THRESHOLD",
    "TRIGGER",
    "CONSEQUENCE",
    "DEPENDENCY",
    "CONSTRAINT",
    "CAPACITY",
    "RESOURCE",
    "TENSION",
    "INFLUENCE",
    "TRANSITION",
    "STATE",
    "PHASE",
    "VECTOR",
    "DIMENSION",
    "TERNARY_STATE",
    "ATTUNEMENT",
];

/// Source supplying the Domain (D-25) or Client (C-25) extension ring (capped at 25 terms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum RingExtensionSource {
    None,
    Static {
        ring_name: String,
        terms: Vec<String>,
    },
    /// Validates an offline-pinned snapshot of certified terms exported from `NVIDIA/auto-ontology`
    /// (zero runtime network calls; fails closed if `certified_only` is false).
    NvidiaAutoOntology(NvidiaAutoOntologyConfig),
}

/// Offline-pinned certified term snapshot exported from `NVIDIA/auto-ontology`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NvidiaAutoOntologyConfig {
    /// Source database catalog / namespace identifier.
    pub catalog_name: String,
    /// Mandatory certification gate: compilation fails closed if `false`.
    pub certified_only: bool,
    /// Pinned certified term snapshot for deterministic offline verification.
    pub imported_terms: Vec<String>,
}

/// Selectable ontology preset for a deployment.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OntologyPreset {
    #[default]
    Basic10,
    Go50 {
        /// Domain ring (D-25: max 25 terms — natively accepts NVIDIA Auto-Ontology).
        d25: RingExtensionSource,
        /// Client ring (C-25: max 25 terms — natively accepts NVIDIA Auto-Ontology).
        c25: RingExtensionSource,
    },
    NvidiaAutoOntology(NvidiaAutoOntologyConfig),
    Custom {
        name: String,
        terms: Vec<String>,
    },
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OntologyError {
    #[error("ring `{ring}` exceeded maximum 25-term budget (got {count})")]
    RingBudgetExceeded { ring: &'static str, count: usize },
    #[error("ontology contains zero valid terms")]
    EmptyOntology,
    #[error("term `{0}` is not an exact member of the active ontology")]
    UnknownTerm(String),
    #[error("empty or whitespace-only ontology term is forbidden")]
    InvalidTermSyntax,
    #[error("uncertified auto-ontology snapshot rejected (certified_only must be true)")]
    UncertifiedImportRejected,
}

/// Compiled, immutable, exact-match ontology board ready for O(log N) validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledOntology {
    pub label: String,
    pub public_warning: Option<&'static str>,
    pub global_terms: BTreeSet<String>,
    pub d25_terms: BTreeSet<String>,
    pub c25_terms: BTreeSet<String>,
}

/// wave125: names/terms refuse the extended invisible/bidi set;
/// require_term echoes are bounded/masked.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 128 && !s.chars().any(is_invisible)
}

impl CompiledOntology {
    /// Compile and validate an `OntologyPreset` fail-closed.
    pub fn compile(preset: &OntologyPreset) -> Result<Self, OntologyError> {
        match preset {
            OntologyPreset::Basic10 => Ok(Self {
                label: "basic10".into(),
                public_warning: None,
                global_terms: BASIC10_TERMS.iter().map(|s| (*s).to_string()).collect(),
                d25_terms: BTreeSet::new(),
                c25_terms: BTreeSet::new(),
            }),
            OntologyPreset::Go50 { d25, c25 } => {
                let d25_terms = extract_ring("D-25", d25, 25)?;
                let c25_terms = extract_ring("C-25", c25, 25)?;
                // wave86: a term in both rings, or already in GO-50, was
                // accepted with ambiguous membership (total deduped it).
                let global: BTreeSet<&str> = GO50_TERMS.iter().copied().collect();
                if d25_terms.iter().any(|t| c25_terms.contains(t))
                    || d25_terms
                        .iter()
                        .chain(c25_terms.iter())
                        .any(|t| global.contains(t.as_str()))
                {
                    return Err(OntologyError::InvalidTermSyntax);
                }
                Ok(Self {
                    label: "go50+d25+c25".into(),
                    public_warning: Some(GO50_PUBLIC_WARNING),
                    global_terms: GO50_TERMS.iter().map(|s| (*s).to_string()).collect(),
                    d25_terms,
                    c25_terms,
                })
            }
            OntologyPreset::NvidiaAutoOntology(cfg) => {
                if !cfg.certified_only {
                    return Err(OntologyError::UncertifiedImportRejected);
                }
                if !valid_name(&cfg.catalog_name) {
                    return Err(OntologyError::InvalidTermSyntax);
                }
                let terms = validate_term_list(&cfg.imported_terms)?;
                if terms.is_empty() {
                    return Err(OntologyError::EmptyOntology);
                }
                Ok(Self {
                    label: format!("nvidia-auto-ontology:{}", cfg.catalog_name),
                    public_warning: None,
                    global_terms: terms,
                    d25_terms: BTreeSet::new(),
                    c25_terms: BTreeSet::new(),
                })
            }
            OntologyPreset::Custom { name, terms } => {
                if !valid_name(name) {
                    return Err(OntologyError::InvalidTermSyntax);
                }
                let set = validate_term_list(terms)?;
                if set.is_empty() {
                    return Err(OntologyError::EmptyOntology);
                }
                Ok(Self {
                    label: format!("custom:{name}"),
                    public_warning: None,
                    global_terms: set,
                    d25_terms: BTreeSet::new(),
                    c25_terms: BTreeSet::new(),
                })
            }
        }
    }

    /// Strict exact-match term check (no prefix, substring, or fuzzy leakage).
    pub fn contains_exact(&self, term: &str) -> bool {
        self.global_terms.contains(term)
            || self.d25_terms.contains(term)
            || self.c25_terms.contains(term)
    }

    /// Validate that a term exists in the active ontology or fail closed.
    pub fn require_term(&self, term: &str) -> Result<(), OntologyError> {
        if self.contains_exact(term) {
            Ok(())
        } else {
            Err(OntologyError::UnknownTerm(bounded(term)))
        }
    }

    pub fn total_terms(&self) -> usize {
        self.global_terms
            .union(&self.d25_terms)
            .cloned()
            .collect::<BTreeSet<_>>()
            .union(&self.c25_terms)
            .count()
    }
}

fn extract_ring(
    ring: &'static str,
    src: &RingExtensionSource,
    max_terms: usize,
) -> Result<BTreeSet<String>, OntologyError> {
    let raw = match src {
        RingExtensionSource::None => return Ok(BTreeSet::new()),
        RingExtensionSource::Static { ring_name, terms } => {
            if !valid_name(ring_name) {
                return Err(OntologyError::InvalidTermSyntax);
            }
            terms
        }
        RingExtensionSource::NvidiaAutoOntology(cfg) => {
            if !cfg.certified_only {
                return Err(OntologyError::UncertifiedImportRejected);
            }
            if !valid_name(&cfg.catalog_name) {
                return Err(OntologyError::InvalidTermSyntax);
            }
            &cfg.imported_terms
        }
    };
    let set = validate_term_list(raw)?;
    if set.is_empty() {
        return Err(OntologyError::EmptyOntology);
    }
    if set.len() > max_terms {
        return Err(OntologyError::RingBudgetExceeded {
            ring,
            count: set.len(),
        });
    }
    Ok(set)
}

fn validate_term_list(terms: &[String]) -> Result<BTreeSet<String>, OntologyError> {
    if terms.len() > 10_000 {
        return Err(OntologyError::InvalidTermSyntax);
    }
    let mut set = BTreeSet::new();
    for t in terms {
        if t.trim().is_empty() || t != t.trim() || t.len() > 128 || t.chars().any(is_invisible) {
            return Err(OntologyError::InvalidTermSyntax);
        }
        // Duplicates were silently deduped, evading the 25-term ring
        // budget (26 entries -> 25 unique passed) (wave32).
        if !set.insert(t.clone()) {
            return Err(OntologyError::InvalidTermSyntax);
        }
    }
    Ok(set)
}
