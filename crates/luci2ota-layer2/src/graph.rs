//! Provenance-Grounded Knowledge Graph & Contradiction Detector.
//!
//! Invariant: No node or edge may exist in memory without at least one backing
//! `EvidenceId` from Layer 1 and an explicit `TernaryVerdict` (`Proven`,
//! `Disproven`, or `Unknown`).

use crate::ontology::{CompiledOntology, OntologyError};
use luci2ota_core::{EvidenceId, TernaryVerdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Directed semantic edge kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Supports,
    Contradicts,
    DerivedFrom,
    Supersedes,
    RelatesTo,
}

/// A single ontology-typed, provenance-backed memory node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeNode {
    pub id: String,
    /// Exact term from the compiled active ontology.
    pub ontology_term: String,
    pub label: String,
    pub verdict: TernaryVerdict,
    pub evidence_ids: Vec<EvidenceId>,
}

/// A directed edge between two verified nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub evidence_ids: Vec<EvidenceId>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GraphError {
    #[error("ontology violation: {0}")]
    Ontology(#[from] OntologyError),
    #[error("ungrounded memory rejected: node/edge `{0}` must cite at least one EvidenceId")]
    MissingProvenance(String),
    #[error("dangling edge endpoint `{0}` does not exist in graph")]
    UnknownNode(String),
    #[error("duplicate node `{0}` rejected: provenance/verdict must not be silently overwritten")]
    DuplicateNode(String),
    #[error(
        "invalid node/edge `{0}`: blank/oversized id or label, or duplicate/oversized evidence"
    )]
    Invalid(String),
    #[error("duplicate edge `{0}` rejected: contradictions must not double-count")]
    DuplicateEdge(String),
}

/// Deterministic, zero-syscall provenance memory graph.
#[derive(Debug, Default, Clone)]
pub struct ProvenanceGraph {
    nodes: BTreeMap<String, KnowledgeNode>,
    edges: Vec<KnowledgeEdge>,
}

/// Wave125: extended invisible/bidi set masked; truncation marked.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}') {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 256 && !s.chars().any(is_invisible)
}

impl ProvenanceGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_node(
        &mut self,
        ontology: &CompiledOntology,
        node: KnowledgeNode,
    ) -> Result<(), GraphError> {
        ontology.require_term(&node.ontology_term)?;
        // wave86: padded/control-char node ids and control-char labels
        // were accepted.
        if !valid_id(&node.id)
            || node.label.trim().is_empty()
            || node.label.trim() != node.label
            || node.label.len() > 4096
            || node
                .label
                .chars()
                .any(|c| is_invisible(c) && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}'))
            || node.evidence_ids.len() > 1024
            || node
                .evidence_ids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != node.evidence_ids.len()
        {
            return Err(GraphError::Invalid(bounded(&node.id)));
        }
        if node.evidence_ids.is_empty() {
            return Err(GraphError::MissingProvenance(bounded(&node.id)));
        }
        if self.nodes.contains_key(&node.id) {
            return Err(GraphError::DuplicateNode(bounded(&node.id)));
        }
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    pub fn insert_edge(&mut self, edge: KnowledgeEdge) -> Result<(), GraphError> {
        // wave86: self-edges counted as contradictions; endpoint echoes
        // were unbounded.
        if edge.from == edge.to {
            return Err(GraphError::Invalid(format!(
                "self-edge {}",
                bounded(&edge.from)
            )));
        }
        if edge.evidence_ids.len() > 1024
            || edge
                .evidence_ids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != edge.evidence_ids.len()
        {
            return Err(GraphError::Invalid(format!(
                "{}->{}",
                bounded(&edge.from),
                bounded(&edge.to)
            )));
        }
        if self
            .edges
            .iter()
            .any(|e| e.from == edge.from && e.to == edge.to && e.kind == edge.kind)
        {
            return Err(GraphError::DuplicateEdge(format!(
                "{}->{}",
                bounded(&edge.from),
                bounded(&edge.to)
            )));
        }
        if edge.evidence_ids.is_empty() {
            return Err(GraphError::MissingProvenance(format!(
                "{}->{}",
                bounded(&edge.from),
                bounded(&edge.to)
            )));
        }
        if !self.nodes.contains_key(&edge.from) {
            return Err(GraphError::UnknownNode(bounded(&edge.from)));
        }
        if !self.nodes.contains_key(&edge.to) {
            return Err(GraphError::UnknownNode(bounded(&edge.to)));
        }
        self.edges.push(edge);
        Ok(())
    }

    pub fn get_node(&self, id: &str) -> Option<&KnowledgeNode> {
        self.nodes.get(id)
    }

    /// Deterministically return all recorded contradictions (SITG pattern analysis).
    pub fn find_contradictions(&self) -> Vec<(&KnowledgeNode, &KnowledgeNode)> {
        self.edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Contradicts)
            .filter_map(|e| Some((self.nodes.get(&e.from)?, self.nodes.get(&e.to)?)))
            .collect()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ontology::OntologyPreset;
    use luci2ota_core::{DeviceId, EvidenceId};

    fn node(id: &str, verdict: TernaryVerdict) -> KnowledgeNode {
        KnowledgeNode {
            id: id.to_string(),
            ontology_term: "ENTITY".to_string(),
            label: id.to_string(),
            verdict,
            evidence_ids: vec![EvidenceId::new(DeviceId::new("dev"), 1)],
        }
    }

    #[test]
    fn duplicate_node_rejected_not_overwritten() {
        let ont = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
        let mut g = ProvenanceGraph::new();
        g.insert_node(&ont, node("n1", TernaryVerdict::Proven))
            .unwrap();
        let err = g.insert_node(&ont, node("n1", TernaryVerdict::Disproven));
        assert_eq!(err, Err(GraphError::DuplicateNode("n1".to_string())));
        assert_eq!(g.get_node("n1").unwrap().verdict, TernaryVerdict::Proven);
    }
}
