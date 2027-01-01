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

/// Wave149: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave149: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn invisible(c: char) -> bool {
    is_invisible(c)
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
#[allow(dead_code)]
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
            a[2].as_u64()
                .filter(|p| *p <= 255)
                .ok_or_else(|| err("edge pred must be an integer in [0,255]"))? as u8
        } else {
            0
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < n && (y as usize) < n => {
                if x == y {
                    return Err(err("self-loop edge rejected"));
                }
                edges.push((x as u32, y as u32, p));
            }
            _ => return Err(err("edge out of range")),
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let types: Vec<u8> = match input.get("node_types") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .filter(|a| a.len() == n)
                .ok_or_else(|| err("node_types must be an array of length n"))?;
            a.iter()
                .map(|v| {
                    v.as_u64()
                        .filter(|t| *t <= 255)
                        .map(|t| t as u8)
                        .ok_or_else(|| err("node_types entries must be integers in [0,255]"))
                })
                .collect::<Result<Vec<u8>, OrganelleError>>()?
        }
    };
    let ids: Vec<String> = match input.get("node_ids") {
        None => Vec::new(),
        Some(v) => {
            let a = v
                .as_array()
                .filter(|a| a.len() == n)
                .ok_or_else(|| err("node_ids must be an array of length n"))?;
            let mut seen = std::collections::HashSet::new();
            let mut ids = Vec::with_capacity(n);
            for v in a {
                let id = v
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| err("node_ids entries must be non-blank strings"))?;
                if !seen.insert(id.to_string()) {
                    return Err(err("node_ids must be unique"));
                }
                ids.push(id.to_string());
            }
            ids
        }
    };
    let nodes = (0..n)
        .map(|i| NodeMeta {
            id: ids.get(i).cloned().unwrap_or_else(|| i.to_string()),
            graph: 0,
            type_id: types.get(i).copied().unwrap_or(0),
            status: String::new(),
        })
        .collect();
    let type_names: Vec<String> = match input.get("type_names") {
        None => vec!["?".to_string()],
        Some(v) => {
            let a = v
                .as_array()
                .ok_or_else(|| err("type_names must be an array of strings"))?;
            a.iter()
                .map(|v| {
                    v.as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from)
                        .ok_or_else(|| err("type_names entries must be non-blank strings"))
                })
                .collect::<Result<Vec<String>, OrganelleError>>()?
        }
    };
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
    let series_v = field(input, "series")?;
    let a = series_v
        .as_array()
        .ok_or_else(|| err(format!("series must be an array, got {}", shape(series_v))))?;
    if a.len() > 1_000_000 {
        return Err(err("series too long"));
    }
    a.iter()
        .enumerate()
        .map(|(i, v)| {
            // Integer magnitude compared before f64 conversion.
            let exact = if let Some(u) = v.as_u64() {
                (u <= 9_007_199_254_740_992).then_some(u as f64)
            } else if let Some(i) = v.as_i64() {
                (i.unsigned_abs() <= 9_007_199_254_740_992).then_some(i as f64)
            } else {
                v.as_f64()
            };
            exact.filter(|x| x.is_finite()).ok_or_else(|| {
                err(format!(
                    "series[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(v)
                ))
            })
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
    // One detector, one vote: duplicate names (direct API) count once.
    // Wave149: later entries' points were silently dropped with the
    // duplicate; merge points instead (handler rejects duplicates).
    let mut uniq: Vec<DetectorVotes> = Vec::new();
    for d in detectors {
        if let Some(u) = uniq.iter_mut().find(|u| u.detector == d.detector) {
            u.points.extend(d.points.iter().copied());
        } else {
            uniq.push(d.clone());
        }
    }
    let detectors = &uniq;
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
    // Wave114: unsorted/duplicate direct-API changepoints silently
    // merged segments; sort and dedup first.
    let mut cps: Vec<usize> = cps.to_vec();
    cps.sort_unstable();
    cps.dedup();
    let mut segs = Vec::new();
    let mut start = 0usize;
    for &cp in cps.iter().chain(std::iter::once(&y.len())) {
        let cp = cp.min(y.len());
        if cp <= start {
            continue;
        }
        let slice = &y[start..cp];
        // Wave114: input-order summation lost small genuine terms
        // between large cancelling ones; Neumaier compensation.
        let mut direct = 0.0f64;
        let mut comp = 0.0f64;
        for v in slice {
            let t = direct + v;
            if direct.abs() >= v.abs() {
                comp += (direct - t) + v;
            } else {
                comp += (v - t) + direct;
            }
            direct = t;
        }
        let direct = direct + comp;
        // Partial sums can overflow although total/mean are finite
        // (cancellation); rescale by max magnitude only then, direct
        // sum unchanged when finite. Genuine overflow stays inf/NaN
        // for the op handler to reject.
        let total = if direct.is_finite() {
            direct
        } else {
            let scale = slice.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if scale > 0.0 && scale.is_finite() {
                slice.iter().map(|v| v / scale).sum::<f64>() * scale
            } else {
                direct
            }
        };
        let total = if total == 0.0 { 0.0 } else { total };
        segs.push(Segment {
            start,
            end: cp,
            mean: {
                let m = total / slice.len() as f64;
                if m == 0.0 {
                    0.0
                } else {
                    m
                }
            },
            total,
            length: slice.len(),
        });
        start = cp;
    }
    segs
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "vote" => {
            check_fields(input, &["detectors", "tolerance", "min_votes", "series"])?;
            // Optionals first: mistyped tolerance/min_votes/series were
            // masked by malformed detectors.
            let d = EnsembleConfig::default();
            let tolerance = match input.get("tolerance") {
                None => d.tolerance,
                Some(v) => v.as_u64().filter(|t| *t <= 1_000_000).ok_or_else(|| {
                    err(format!(
                        "tolerance must be an integer in [0,1000000], got {}",
                        shape(v)
                    ))
                })? as usize,
            };
            let min_votes = match input.get("min_votes") {
                None => d.min_votes,
                Some(v) => {
                    let m = v.as_u64().ok_or_else(|| {
                        err(format!(
                            "min_votes must be a positive integer, got {}",
                            shape(v)
                        ))
                    })?;
                    if m == 0 {
                        return Err(err("min_votes must be a positive integer, got 0"));
                    }
                    m as usize
                }
            };
            let series = match input.get("series") {
                None => None,
                Some(_) => Some(series_from_input(input)?),
            };
            let dets_v = field(input, "detectors")?;
            let dets = dets_v
                .as_array()
                .ok_or_else(|| err(format!("detectors must be an array, got {}", shape(dets_v))))?;
            if dets.is_empty() || dets.len() > 100_000 {
                return Err(err("detectors must be 1..=100000"));
            }
            // Borrowed shape/identity budget before converting points
            // or cloning names: points cap and total name chars.
            let mut total_points = 0usize;
            let mut total_name_chars = 0usize;
            for (di, det) in dets.iter().enumerate() {
                check_fields(det, &["detector", "points"])?;
                let name_v = det.get("detector").ok_or_else(|| {
                    err(format!("detectors[{di}].detector: missing required field"))
                })?;
                let name = name_v.as_str().ok_or_else(|| {
                    err(format!(
                        "detectors[{di}].detector must be a string, got {}",
                        shape(name_v)
                    ))
                })?;
                if name.trim().is_empty()
                    || name.trim() != name
                    || name.chars().count() > 4096
                    || name.chars().any(invisible)
                {
                    return Err(err(
                        "detector name must be non-blank unpadded, <= 4096 chars, no control characters",
                    ));
                }
                total_name_chars += name.chars().count();
                if total_name_chars > 1_000_000 {
                    return Err(err("detector name chars exceed 1000000 total"));
                }
                let pts_v = det.get("points").ok_or_else(|| {
                    err(format!("detectors[{di}].points: missing required field"))
                })?;
                let pts = pts_v.as_array().ok_or_else(|| {
                    err(format!(
                        "detectors[{di}].points must be an array, got {}",
                        shape(pts_v)
                    ))
                })?;
                total_points += pts.len();
                if total_points > 100_000 {
                    return Err(err("detector points capped at 100000 total"));
                }
            }
            let mut seen = std::collections::HashSet::new();
            let mut detectors: Vec<DetectorVotes> = Vec::with_capacity(dets.len());
            for (di, det) in dets.iter().enumerate() {
                let name = det["detector"].as_str().unwrap();
                if !seen.insert(name.to_string()) {
                    return Err(err(
                        "detector names must be unique (one detector, one vote)",
                    ));
                }
                let points = det["points"].as_array().unwrap().iter().enumerate()
                    .map(|(pi, v)| {
                        v.as_u64().filter(|p| *p <= 1_000_000).map(|v| v as usize)
                            .ok_or_else(|| err(format!(
                                "detectors[{di}].points[{pi}] must be an integer in [0,1000000], got {}",
                                shape(v))))
                    })
                    .collect::<Result<Vec<usize>, OrganelleError>>()?;
                let mut seen_pts = std::collections::HashSet::new();
                if points.iter().any(|p| !seen_pts.insert(*p)) {
                    return Err(err("detector points must be unique per detector"));
                }
                detectors.push(DetectorVotes {
                    detector: name.to_string(),
                    points,
                });
            }
            let cfg = EnsembleConfig {
                tolerance,
                min_votes,
            };
            let boundaries = ensemble_vote(&detectors, &cfg);
            let confirmed = confirmed_points(&boundaries);
            let mut out = serde_json::json!({"boundaries": serde_json::to_value(&boundaries).unwrap(),
                "confirmed": confirmed});
            if let Some(y) = series {
                if y.is_empty() {
                    return Err(err("series must not be empty"));
                }
                if confirmed.iter().any(|&cp| cp > y.len()) {
                    return Err(err("confirmed changepoint beyond series length"));
                }
                let segs = segments(&y, &confirmed);
                if segs
                    .iter()
                    .any(|s| !s.total.is_finite() || !s.mean.is_finite())
                {
                    return Err(err("segment total not finite"));
                }
                out["segments"] = serde_json::to_value(segs).unwrap();
            }
            Ok(out)
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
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
            description: "Diameter-bounded ensemble vote; detectors 1..=100000 unique names; points unique per detector capped 100000 total; tolerance default 7 in [0, 1000000]; min_votes default 2 positive; series capped 1000000 finite; integers within 2^53; diameter-bounded clusters; median representative".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["detectors"],"properties":{"detectors":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["detector","points"],"properties":{"detector":{"type":"string","maxLength":4096},"points":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0,"maximum":1000000}}}}},"tolerance":{"type":"integer","minimum":0,"maximum":1000000,"default":7},"min_votes":{"type":"integer","minimum":1,"default":2},"series":{"type":"array","maxItems":1000000,"items":{"type":"number"}}}}),
            mutation_class: Some(MutationClass::ReadOnly),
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
