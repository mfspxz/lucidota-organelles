//! ref-union-find (codon `uf`) — inventory A22 union-find clustering
//! (pattern-analysis-10x/waves/w2/rust/src/cluster.rs:12-83, verbatim logic)
//! + A06 connected components (waves/w1/src/analytics.rs:59-110, adapted
//!   Graph->(n,edges); size-desc renumbering unchanged). ReadOnly, Proven.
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

/// Canonical invisible/bidi lookalike set (wave120): error echo and
/// identities must not carry these raw.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'
                ..='\u{202e}' | '\u{2060}' | '\u{feff}'
        )
}

/// Bounded caller-string echo for errors (wave87: unbounded echo).
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push_str("...");
    }
    out
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", bounded(k))));
        }
    }
    Ok(())
}

use std::collections::HashMap;
pub struct UnionFind {
    parent: Vec<usize>,
    size: Vec<usize>,
}
impl UnionFind {
    pub fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            size: vec![1; n],
        }
    }
    pub fn find(&mut self, mut x: usize) -> usize {
        // direct-API guard: out-of-range index is its own root, no panic
        // (handle_op still rejects out-of-range pairs/edges)
        if x >= self.parent.len() {
            return x;
        }
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        while self.parent[x] != root {
            let nxt = self.parent[x];
            self.parent[x] = root;
            x = nxt;
        }
        root
    }
    pub fn union(&mut self, a: usize, b: usize) {
        if a >= self.parent.len() || b >= self.parent.len() {
            return;
        }
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        if self.size[ra] < self.size[rb] {
            self.parent[ra] = rb;
            self.size[rb] += self.size[ra];
        } else {
            self.parent[rb] = ra;
            self.size[ra] += self.size[rb];
        }
    }
    pub fn clusters(&mut self) -> Vec<Vec<usize>> {
        let mut map: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..self.parent.len() {
            let r = self.find(i);
            map.entry(r).or_default().push(i);
        }
        let mut out: Vec<Vec<usize>> = map.into_values().collect();
        for c in out.iter_mut() {
            c.sort_unstable();
        }
        out.sort_by(|a, b| b.len().cmp(&a.len()).then(a[0].cmp(&b[0])));
        out
    }
}
pub fn cluster_pairs(
    n: usize,
    pairs: &[(usize, usize, f64)],
    threshold: f64,
) -> (Vec<Vec<usize>>, usize) {
    let mut uf = UnionFind::new(n);
    let mut used = 0;
    for &(a, b, s) in pairs {
        if a < n && b < n && s >= threshold {
            uf.union(a, b);
            used += 1;
        }
    }
    (uf.clusters(), used)
}
pub struct ComponentsResult {
    pub comp: Vec<u32>,
    pub sizes: Vec<usize>,
    pub n_singletons: usize,
}
pub fn connected_components(n: usize, edges: &[(usize, usize)]) -> ComponentsResult {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    }
    for &(s, o) in edges {
        if s >= n || o >= n {
            continue;
        }
        let (rs, ro) = (find(&mut parent, s as u32), find(&mut parent, o as u32));
        if rs != ro {
            parent[rs as usize] = ro;
        }
    }
    let mut comp = vec![0u32; n];
    let mut remap: HashMap<u32, u32> = HashMap::new();
    let mut sizes: Vec<usize> = Vec::new();
    for (v, slot) in comp.iter_mut().enumerate() {
        let r = find(&mut parent, v as u32);
        let id = *remap.entry(r).or_insert_with(|| {
            sizes.push(0);
            (sizes.len() - 1) as u32
        });
        *slot = id;
        sizes[id as usize] += 1;
    }
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[b].cmp(&sizes[a]).then(a.cmp(&b)));
    let mut new_id = vec![0u32; sizes.len()];
    let mut new_sizes = vec![0usize; sizes.len()];
    for (new, &old) in order.iter().enumerate() {
        new_id[old] = new as u32;
        new_sizes[new] = sizes[old];
    }
    for c in comp.iter_mut() {
        *c = new_id[*c as usize];
    }
    let n_singletons = new_sizes.iter().filter(|&&s| s == 1).count();
    ComponentsResult {
        comp,
        sizes: new_sizes,
        n_singletons,
    }
}
fn parse_n(input: &Value) -> Result<usize, OrganelleError> {
    let n_u64 = input["n"].as_u64().ok_or_else(|| err("n required"))?;
    // Wave120: bound in u64 before casting (32-bit truncation).
    if n_u64 > 1_000_000 {
        return Err(err("n out of range"));
    }
    Ok(n_u64 as usize)
}
/// Exact score >= threshold: integer operands compare in i128, never
/// through f64 (2^53+1 rounds to 2^53 as f64, wave87).
fn exact_ge(score: &Value, threshold: &Value) -> bool {
    fn as_int(v: &Value) -> Option<i128> {
        v.as_i64()
            .map(i128::from)
            .or_else(|| v.as_u64().map(i128::from))
    }
    fn int_ge_float(i: i128, f: f64) -> bool {
        if f.is_nan() {
            return false;
        }
        if f >= 170141183460469231731687303715884105728.0 {
            return false;
        } // 2^127
        if f < -170141183460469231731687303715884105728.0 {
            return true;
        }
        let t = f.trunc() as i128;
        i > t || (i == t && (f.fract() == 0.0 || f < 0.0))
    }
    match (as_int(score), as_int(threshold)) {
        (Some(s), Some(t)) => s >= t,
        (Some(s), None) => threshold.as_f64().is_some_and(|t| int_ge_float(s, t)),
        (None, Some(t)) => score.as_f64().is_some_and(|s| {
            // s >= t (integer t) iff floor(s) >= t, exactly.
            if s >= 170141183460469231731687303715884105728.0 {
                true
            } else if s < -170141183460469231731687303715884105728.0 {
                false
            } else {
                s.floor() as i128 >= t
            }
        }),
        (None, None) => {
            matches!((score.as_f64(), threshold.as_f64()), (Some(s), Some(t)) if s >= t)
        }
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    if !matches!(op, "cluster" | "components") {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        )));
    }
    check_fields(
        input,
        match op {
            "cluster" => &["n", "pairs", "threshold"],
            _ => &["n", "edges"],
        },
    )?;
    let n = parse_n(input)?;
    match op {
        "cluster" => {
            let threshold = input["threshold"]
                .as_f64()
                .filter(|t| t.is_finite())
                .ok_or_else(|| err("threshold (finite number) required"))?;
            let raw_pairs = input["pairs"]
                .as_array()
                .ok_or_else(|| err("pairs required"))?;
            if raw_pairs.len() > 100_000 {
                return Err(err("too many pairs (max 100000)"));
            }
            let mut pairs = Vec::new();
            let mut seen: std::collections::HashSet<(usize, usize)> =
                std::collections::HashSet::new();
            for p in raw_pairs {
                let a = p
                    .as_array()
                    .filter(|a| a.len() == 3)
                    .ok_or_else(|| err("pair must be [a,b,score]"))?;
                match (a[0].as_u64(), a[1].as_u64(), a[2].as_f64()) {
                    (Some(x), Some(y), Some(s))
                        if x < n as u64 && y < n as u64 && s.is_finite() =>
                    {
                        let (x, y) = (x as usize, y as usize);
                        if x == y {
                            return Err(err("self-pair rejected"));
                        }
                        if !seen.insert((x.min(y), x.max(y))) {
                            return Err(err("duplicate pair rejected"));
                        }
                        // Exact-integer gate; only passing pairs are
                        // handed to cluster_pairs (at threshold score).
                        if exact_ge(&a[2], &input["threshold"]) {
                            pairs.push((x, y, threshold));
                        }
                    }
                    _ => return Err(err("pair out of range")),
                }
            }
            let (clusters, used) = cluster_pairs(n, &pairs, threshold);
            Ok(serde_json::json!({"clusters": clusters, "pairs_used": used}))
        }
        "components" => {
            let raw_edges = input["edges"]
                .as_array()
                .ok_or_else(|| err("edges required"))?;
            if raw_edges.len() > 100_000 {
                return Err(err("too many edges (max 100000)"));
            }
            let mut edges = Vec::new();
            let mut seen: std::collections::HashSet<(usize, usize)> =
                std::collections::HashSet::new();
            for e in raw_edges {
                let a = e
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| err("edge must be [a,b]"))?;
                match (a[0].as_u64(), a[1].as_u64()) {
                    (Some(x), Some(y)) if x < n as u64 && y < n as u64 => {
                        let (x, y) = (x as usize, y as usize);
                        if x == y {
                            return Err(err("self-edge rejected"));
                        }
                        if !seen.insert((x.min(y), x.max(y))) {
                            return Err(err("duplicate edge rejected"));
                        }
                        edges.push((x, y))
                    }
                    _ => return Err(err("edge out of range")),
                }
            }
            let r = connected_components(n, &edges);
            Ok(
                serde_json::json!({"comp": r.comp, "sizes": r.sizes, "n_singletons": r.n_singletons}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "union-find".to_string(), codon: "uf".to_string(),
        version: "1.0.0".to_string(), description: "Reference union-find organelle: threshold clustering + connected components (inventory A22/A06)".to_string(),
        contracts: vec![
            Contract { op: "cluster".to_string(), description: "cluster n items from scored pairs above threshold".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n", "pairs", "threshold"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"pairs":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":3,"maxItems":3}},"threshold":{"type":"number"}}}),
                mutation_class: None, required_capability: None },
            Contract { op: "components".to_string(), description: "weakly connected components from edges".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n", "edges"],"properties":{"n":{"type":"integer","minimum":0,"maximum":1000000},"edges":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":999999}}}}}),
                mutation_class: None, required_capability: None }
        ],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
        let (c, used) = cluster_pairs(5, &[(0, 1, 5.0), (1, 2, 5.0), (3, 4, 1.0)], 2.0);
        assert_eq!(used, 2);
        assert_eq!(c[0], vec![0, 1, 2]);
        let r = connected_components(6, &[(0, 1), (1, 2), (3, 4)]);
        assert_eq!(r.sizes, vec![3, 2, 1]);
        assert_eq!(r.n_singletons, 1);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
