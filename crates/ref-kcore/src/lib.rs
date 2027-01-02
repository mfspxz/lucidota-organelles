//! ref-kcore (codon `kc`) — inventory A05 k-core decomposition
//! (Batagelj-Zaversnik linear). Ported from pattern-analysis-10x/waves/w1/src/
//! analytics.rs:117-175; Graph und_simple adjacency replaced by explicit
//! undirected deduped adjacency from (n, edges), self-loops dropped (original
//! und_simple is neighbour-deduped). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave155: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave155: name the actual JSON shape; missing vs null vs mistyped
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

pub struct KCoreResult {
    pub core: Vec<u32>,
    pub hist: Vec<(u32, usize)>,
    pub max_core: u32,
}
pub fn k_core(n: usize, edges: &[(usize, usize)]) -> KCoreResult {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut e: Vec<(usize, usize)> = edges
        .iter()
        .filter(|(a, b)| a != b && *a < n && *b < n)
        .map(|&(a, b)| if a < b { (a, b) } else { (b, a) })
        .collect();
    e.sort_unstable();
    e.dedup();
    for (a, b) in e {
        adj[a].push(b);
        adj[b].push(a);
    }
    let mut deg: Vec<usize> = adj.iter().map(|a| a.len()).collect();
    let max_d = *deg.iter().max().unwrap_or(&0);
    let mut bin = vec![0usize; max_d + 1];
    for &d in &deg {
        bin[d] += 1;
    }
    let mut start = vec![0usize; max_d + 2];
    for d in 1..=max_d {
        start[d] = start[d - 1] + bin[d - 1];
    }
    let mut vert = vec![0usize; n];
    let mut pos = vec![0usize; n];
    {
        let mut cur = start.clone();
        for v in 0..n {
            let p = cur[deg[v]];
            vert[p] = v;
            pos[v] = p;
            cur[deg[v]] += 1;
        }
    }
    let mut core = vec![0u32; n];
    for i in 0..n {
        let v = vert[i];
        core[v] = deg[v] as u32;
        for &u in &adj[v] {
            let du = deg[u];
            if du > deg[v] {
                let (pu, pw) = (pos[u], start[du]);
                let w = vert[pw];
                if u != w {
                    vert[pu] = w;
                    vert[pw] = u;
                    pos[u] = pw;
                    pos[w] = pu;
                }
                start[du] += 1;
                deg[u] -= 1;
            }
        }
    }
    let max_core = *core.iter().max().unwrap_or(&0);
    let mut counts: std::collections::BTreeMap<u32, usize> = std::collections::BTreeMap::new();
    for &c in &core {
        *counts.entry(c).or_insert(0) += 1;
    }
    KCoreResult {
        core,
        hist: counts.into_iter().collect(),
        max_core,
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "k_core" => {
            check_fields(input, &["n", "edges"])?;
            let n_v = field(input, "n")?;
            let n_u64 = n_v
                .as_u64()
                .ok_or_else(|| err(format!("n must be an integer, got {}", shape(n_v))))?;
            // Wave120: bound in u64 before casting (32-bit truncation).
            if n_u64 > 1_000_000 {
                return Err(err("n out of range"));
            }
            let n = n_u64 as usize;
            let edges_v = field(input, "edges")?;
            let raw_edges = edges_v
                .as_array()
                .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
            if raw_edges.len() > 1_000_000 {
                return Err(err("edges out of range"));
            }
            let mut edges = Vec::new();
            let mut seen: std::collections::HashSet<(usize, usize)> =
                std::collections::HashSet::new();
            for (i, e) in raw_edges.iter().enumerate() {
                // Wave155: mistyped endpoints were "edge out of range",
                // masking shape errors as range errors.
                let a = e
                    .as_array()
                    .ok_or_else(|| err(format!("edges[{i}] must be an array, got {}", shape(e))))?;
                if a.len() != 2 {
                    return Err(err(format!(
                        "edges[{i}] must have length 2, got length {}",
                        a.len()
                    )));
                }
                let mut xy = [0u64; 2];
                for (j, v) in a.iter().enumerate() {
                    xy[j] = v.as_u64().ok_or_else(|| {
                        err(format!(
                            "edges[{i}][{j}] must be an integer, got {}",
                            shape(v)
                        ))
                    })?;
                }
                let (x, y) = (xy[0], xy[1]);
                if x >= n as u64 || y >= n as u64 {
                    return Err(err("edge out of range"));
                }
                let (x, y) = (x as usize, y as usize);
                if x == y {
                    return Err(err("self-loop edge rejected"));
                }
                if !seen.insert((x.min(y), x.max(y))) {
                    return Err(err("duplicate edge rejected"));
                }
                edges.push((x, y))
            }
            let r = k_core(n, &edges);
            Ok(serde_json::json!({"core": r.core, "max_core": r.max_core,
                "hist": r.hist.iter().map(|(k, c)| serde_json::json!({"k": k, "count": c})).collect::<Vec<_>>()}))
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
        name: "kcore".to_string(),
        codon: "kc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference k-core decomposition organelle (inventory A05); edge row/endpoint shape distinct from range; error echoes no invisible/control; missing/null/mistyped fields distinct".to_string(),
        contracts: vec![Contract {
            op: "k_core".to_string(),
            description: "Batagelj-Zaversnik core numbers, undirected".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n","edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":1000000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":999999}}}}}),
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
    use super::*;
    #[test]
    fn known() {
        let k = k_core(5, &[(0, 1), (1, 2), (2, 0), (0, 3)]);
        assert_eq!(k.core, vec![2, 2, 2, 1, 0]);
        assert_eq!(k.max_core, 2);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
