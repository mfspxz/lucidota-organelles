//! The Pattern record — Amendment 4 §A4.4's atom, verbatim in shape:
//! content-addressed id, three graph refs (conditions / response /
//! exceptions), per-provenance support counts (never pooled, A4.3),
//! and a version. Patterns are immutable once stored; refinement is a
//! new version (A4.4(3)), created through `PatternStore::revise`.

use crate::graph::GraphId;
use crate::sha256::sha256;

/// Content address of one immutable pattern version: sha256 of the
/// canonical record encoding (see `PatternDraft::canonical_record`).
pub type PatternId = [u8; 32];

const PATTERN_DOMAIN: &[u8] = b"cute-city/pattern/v1\0";

/// Support / counterexample counts split by epistemic provenance
/// (A4.3). The classes are never summed into a single number anywhere
/// in this crate: pooling lets the weakest evidence impersonate the
/// strongest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupportCounts {
    pub observed: u32,
    pub self_reported: u32,
    pub inferred: u32,
}

impl SupportCounts {
    pub fn observed(n: u32) -> Self {
        SupportCounts {
            observed: n,
            self_reported: 0,
            inferred: 0,
        }
    }
}

/// Everything about a pattern except its identity and version lineage.
/// The store derives `Pattern` (and its id) from a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternDraft {
    pub conditions: GraphId,
    pub response: GraphId,
    pub exceptions: GraphId,
    /// Opaque pointer to the sealed instance set (A4.1). Sealing itself
    /// is §2.3 machinery, outside this lane; the representation layer
    /// carries the pointer and hashes it into the id.
    pub evidence: String,
    pub support: SupportCounts,
    pub counterexamples: SupportCounts,
    /// Taxonomy layer labels (A4.1 multi-labels). Canonical form sorts
    /// them, so label order does not affect identity.
    pub layers: Vec<String>,
}

impl PatternDraft {
    /// Canonical record bytes for a given version + predecessor. The
    /// pattern id is sha256 of exactly this string.
    pub fn canonical_record(&self, version: u32, prev: Option<&PatternId>) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(PATTERN_DOMAIN);
        buf.extend_from_slice(&version.to_le_bytes());
        match prev {
            None => buf.push(0),
            Some(p) => {
                buf.push(1);
                buf.extend_from_slice(p);
            }
        }
        buf.extend_from_slice(&self.conditions);
        buf.extend_from_slice(&self.response);
        buf.extend_from_slice(&self.exceptions);
        buf.extend_from_slice(&(self.evidence.len() as u32).to_le_bytes());
        buf.extend_from_slice(self.evidence.as_bytes());
        for counts in [&self.support, &self.counterexamples] {
            buf.extend_from_slice(&counts.observed.to_le_bytes());
            buf.extend_from_slice(&counts.self_reported.to_le_bytes());
            buf.extend_from_slice(&counts.inferred.to_le_bytes());
        }
        let mut layers = self.layers.clone();
        layers.sort();
        layers.dedup();
        buf.extend_from_slice(&(layers.len() as u32).to_le_bytes());
        for layer in &layers {
            buf.extend_from_slice(&(layer.len() as u32).to_le_bytes());
            buf.extend_from_slice(layer.as_bytes());
        }
        buf
    }

    pub fn id_for(&self, version: u32, prev: Option<&PatternId>) -> PatternId {
        sha256(&self.canonical_record(version, prev))
    }
}

/// An immutable, stored pattern version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub id: PatternId,
    pub version: u32,
    /// The previous version's id; `None` exactly for version 1.
    pub prev: Option<PatternId>,
    pub conditions: GraphId,
    pub response: GraphId,
    pub exceptions: GraphId,
    pub evidence: String,
    pub support: SupportCounts,
    pub counterexamples: SupportCounts,
    pub layers: Vec<String>,
}

impl Pattern {
    /// A4.4(1): confidence is a predictive claim computed from OBSERVED
    /// counts only — Laplace-smoothed rate
    /// `(s_obs + 1) / (s_obs + c_obs + 2)`. Self-reported and inferred
    /// counts are stored beside it and never enter the formula.
    /// Calibration checking (ECE ≤ 0.10, else the value is withdrawn in
    /// favour of raw counts) is protocol machinery above this layer;
    /// this function only states the formula.
    pub fn confidence(&self) -> f64 {
        let s = self.support.observed as f64;
        let c = self.counterexamples.observed as f64;
        (s + 1.0) / (s + c + 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> PatternDraft {
        PatternDraft {
            conditions: [1u8; 32],
            response: [2u8; 32],
            exceptions: [3u8; 32],
            evidence: "instances://sealed/1".to_string(),
            support: SupportCounts::observed(5),
            counterexamples: SupportCounts::observed(1),
            layers: vec!["Selective".to_string(), "Rejection".to_string()],
        }
    }

    #[test]
    fn id_stable_and_version_sensitive() {
        let d = draft();
        assert_eq!(d.id_for(1, None), d.id_for(1, None));
        assert_ne!(d.id_for(1, None), d.id_for(2, Some(&[9u8; 32])));
    }

    #[test]
    fn layer_order_does_not_affect_id() {
        let mut d2 = draft();
        d2.layers.reverse();
        assert_eq!(draft().id_for(1, None), d2.id_for(1, None));
    }

    #[test]
    fn confidence_uses_observed_only() {
        let mut d = draft();
        d.support = SupportCounts {
            observed: 3,
            self_reported: 100,
            inferred: 100,
        };
        d.counterexamples = SupportCounts::observed(1);
        let p = Pattern {
            id: d.id_for(1, None),
            version: 1,
            prev: None,
            conditions: d.conditions,
            response: d.response,
            exceptions: d.exceptions,
            evidence: d.evidence.clone(),
            support: d.support,
            counterexamples: d.counterexamples,
            layers: d.layers.clone(),
        };
        // (3+1)/(3+1+2) = 2/3, regardless of the 200 non-observed counts.
        assert!((p.confidence() - 2.0 / 3.0).abs() < 1e-12);
    }
}
