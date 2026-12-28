//! ref-cpd-ensemble (codon `ce`) — A32 ensemble vote, verbatim w3 temporal ensemble.rs:1-149. ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

// ---- Graph shim: same fields/methods the ported code uses, built from
// explicit (n, edges[, node_types, type_names, node_ids]) input. ----
pub const GRAPH_CODE: u8 = 0;
pub const GRAPH_KNOWLEDGE: u8 = 1;
pub fn predicate_name(id: u8) -> &'static str {
    match id {
        0 => "defines",
        1 => "listed_in",
        2 => "parent",
        3 => "contains_link",
        4 => "imports",
        5 => "contains",
        _ => "?",
    }
}
#[derive(Debug, Clone)]
pub struct NodeMeta {
    pub id: String,
    pub graph: u8,
    pub type_id: u8,
    pub status: String,
}
pub struct Graph {
    pub nodes: Vec<NodeMeta>,
    pub type_names: Vec<String>,
    pub edges: Vec<(u32, u32, u8)>,
    pub und_simple: Vec<Vec<u32>>,
    pub und_typed: Vec<Vec<(u32, u8)>>,
}
impl Graph {
    pub fn n_nodes(&self) -> usize {
        self.nodes.len()
    }
    pub fn und_degree(&self, v: usize) -> usize {
        self.und_simple[v].len()
    }
    pub fn type_name(&self, v: usize) -> &str {
        self.type_names
            .get(self.nodes[v].type_id as usize)
            .map(|s| s.as_str())
            .unwrap_or("?")
    }
}
#[allow(dead_code)] // template helper retained for parity/future ops
fn graph_from_input(input: &Value) -> Result<Graph, OrganelleError> {
    let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as usize;
    if n > 1_000_000 {
        return Err(err("n out of range"));
    }
    let mut edges: Vec<(u32, u32, u8)> = Vec::new();
    for e in input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?
    {
        let a = e
            .as_array()
            .filter(|a| a.len() == 2 || a.len() == 3)
            .ok_or_else(|| err("edge must be [a,b] or [a,b,pred]"))?;
        let (x, y) = (a[0].as_u64(), a[1].as_u64());
        let p = if a.len() == 3 {
            a[2].as_u64().unwrap_or(0) as u8
        } else {
            0
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x != y {
                    edges.push((x as u32, y as u32, p));
                }
            }
            _ => return Err(err("edge out of range")),
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let types: Vec<u8> = input["node_types"]
        .as_array()
        .map(|a| a.iter().map(|v| v.as_u64().unwrap_or(0) as u8).collect())
        .unwrap_or_default();
    let ids: Vec<String> = input["node_ids"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    let nodes = (0..n)
        .map(|i| NodeMeta {
            id: ids.get(i).cloned().unwrap_or_else(|| i.to_string()),
            graph: 0,
            type_id: types.get(i).copied().unwrap_or(0),
            status: String::new(),
        })
        .collect();
    let type_names: Vec<String> = input["type_names"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or("?").to_string())
                .collect()
        })
        .unwrap_or_else(|| vec!["?".to_string()]);
    let mut und_typed: Vec<Vec<(u32, u8)>> = vec![Vec::new(); n];
    for &(s, o, p) in &edges {
        und_typed[s as usize].push((o, p));
        und_typed[o as usize].push((s, p));
    }
    let mut und_simple = Vec::with_capacity(n);
    for adj in und_typed.iter_mut() {
        adj.sort_unstable();
        adj.dedup();
        let mut simple: Vec<u32> = adj.iter().map(|&(v, _)| v).collect();
        simple.dedup();
        und_simple.push(simple);
    }
    Ok(Graph {
        nodes,
        type_names,
        edges,
        und_simple,
        und_typed,
    })
}
fn series_from_input(input: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = input["series"]
        .as_array()
        .ok_or_else(|| err("series required"))?;
    if a.len() > 1_000_000 {
        return Err(err("series too long"));
    }
    a.iter()
        .map(|v| {
            v.as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| err("series must be finite numbers"))
        })
        .collect()
}
// Ensemble voting over CPD detectors (R2 §1.4; benchmark §4C).
//
// Rule: a boundary is CONFIRMED only when >= `min_votes` distinct detectors
// place a changepoint within `tolerance` samples of each other. Single
// detectors never produce output on their own — their candidates are
// reported as UNCONFIRMED for audit, never as segments.
//
// Clustering: all candidate points are pooled, sorted, and greedily
// clustered so that a cluster's DIAMETER (max - min) stays within
// `tolerance`. Single-linkage chaining (join while consecutive gaps are
// small) is explicitly NOT used: on the real W3 run it chained a cluster
// across 331 days and reported its median as one "boundary". A cluster's
// representative is the median of its points; its vote count is the number
// of DISTINCT detectors in it (a detector voting twice in one cluster
// still counts once).

/// One detector's candidate changepoints (series indices).
#[derive(Debug, Clone)]
pub struct DetectorVotes {
    pub detector: String,
    pub points: Vec<usize>,
}

/// An ensemble boundary decision.
#[derive(Debug, Clone, Serialize)]
pub struct Boundary {
    /// Representative series index (median of the cluster).
    pub index: usize,
    /// Detectors that voted for this boundary.
    pub detectors: Vec<String>,
    /// Number of distinct detectors (the vote count).
    pub votes: usize,
    /// All candidate indices in the cluster.
    pub members: Vec<usize>,
    /// Confirmed iff votes >= min_votes.
    pub confirmed: bool,
}

/// A segment between confirmed boundaries, with summary stats.
#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    /// Start index (inclusive) in the series.
    pub start: usize,
    /// End index (exclusive) in the series.
    pub end: usize,
    /// Mean of the series over the segment.
    pub mean: f64,
    /// Total events in the segment.
    pub total: f64,
    /// Length in samples (days).
    pub length: usize,
}

/// Ensemble configuration.
#[derive(Debug, Clone, Copy)]
pub struct EnsembleConfig {
    /// Max gap (samples) between candidate points in one cluster.
    pub tolerance: usize,
    /// Minimum distinct detectors for CONFIRMED.
    pub min_votes: usize,
}

impl Default for EnsembleConfig {
    fn default() -> Self {
        EnsembleConfig {
            tolerance: 7,
            min_votes: 2,
        }
    }
}

/// Vote: cluster all detectors' candidates, confirm clusters with >= min_votes.
pub fn ensemble_vote(detectors: &[DetectorVotes], cfg: &EnsembleConfig) -> Vec<Boundary> {
    let mut pooled: Vec<(usize, usize)> = Vec::new(); // (index, detector_idx)
    for (di, d) in detectors.iter().enumerate() {
        for &p in &d.points {
            pooled.push((p, di));
        }
    }
    pooled.sort();
    let mut boundaries = Vec::new();
    let mut i = 0;
    while i < pooled.len() {
        // Diameter-bounded cluster: all members within `tolerance` of the
        // cluster's FIRST point. (Single-linkage chaining across a long
        // run of 7-day hops is the failure this guards against.)
        let start = pooled[i].0;
        let mut j = i;
        let mut members = vec![pooled[i].0];
        let mut dets = vec![pooled[i].1];
        while j + 1 < pooled.len() && pooled[j + 1].0 - start <= cfg.tolerance {
            j += 1;
            members.push(pooled[j].0);
            dets.push(pooled[j].1);
        }
        dets.sort();
        dets.dedup();
        let mut sorted_members = members.clone();
        sorted_members.sort();
        let rep = sorted_members[sorted_members.len() / 2];
        boundaries.push(Boundary {
            index: rep,
            detectors: dets
                .iter()
                .map(|&di| detectors[di].detector.clone())
                .collect(),
            votes: dets.len(),
            members,
            confirmed: dets.len() >= cfg.min_votes,
        });
        i = j + 1;
    }
    boundaries
}

/// Confirmed changepoint indices (representatives), sorted.
pub fn confirmed_points(boundaries: &[Boundary]) -> Vec<usize> {
    let mut pts: Vec<usize> = boundaries
        .iter()
        .filter(|b| b.confirmed)
        .map(|b| b.index)
        .collect();
    pts.sort();
    pts.dedup();
    pts
}

/// Segment the series at confirmed changepoints.
pub fn segments(y: &[f64], cps: &[usize]) -> Vec<Segment> {
    let mut segs = Vec::new();
    let mut start = 0usize;
    for &cp in cps.iter().chain(std::iter::once(&y.len())) {
        let cp = cp.min(y.len());
        if cp <= start {
            continue;
        }
        let slice = &y[start..cp];
        let total: f64 = slice.iter().sum();
        segs.push(Segment {
            start,
            end: cp,
            mean: total / slice.len() as f64,
            total,
            length: slice.len(),
        });
        start = cp;
    }
    segs
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "vote" => {
            let dets = input["detectors"]
                .as_array()
                .ok_or_else(|| err("detectors required"))?;
            let detectors: Vec<DetectorVotes> = dets
                .iter()
                .map(|d| DetectorVotes {
                    detector: d["detector"].as_str().unwrap_or("?").to_string(),
                    points: d["points"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_u64().map(|v| v as usize))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect();
            let d = EnsembleConfig::default();
            let cfg = EnsembleConfig {
                tolerance: input["tolerance"].as_u64().unwrap_or(d.tolerance as u64) as usize,
                min_votes: input["min_votes"].as_u64().unwrap_or(d.min_votes as u64) as usize,
            };
            let boundaries = ensemble_vote(&detectors, &cfg);
            let confirmed = confirmed_points(&boundaries);
            let mut out = serde_json::json!({"boundaries": serde_json::to_value(&boundaries).unwrap(),
                "confirmed": confirmed});
            if input.get("series").is_some() {
                let y = series_from_input(input)?;
                out["segments"] = serde_json::to_value(segments(&y, &confirmed)).unwrap();
            }
            Ok(out)
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cpd-ensemble".to_string(),
        codon: "ce".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference CPD ensemble vote organelle (inventory A32)".to_string(),
        contracts: vec![Contract {
            op: "vote".to_string(),
            description: "Diameter-bounded ensemble vote; series optional for segments".to_string(),
            input_schema: serde_json::json!({"type":"object","required":["detectors"]}),
            mutation_class: None,
            required_capability: None,
        }],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
