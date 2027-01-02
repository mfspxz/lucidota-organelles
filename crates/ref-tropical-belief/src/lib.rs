//! ref-tropical-belief (codon `mb`) — exact port of
//! remote-migrations/diogenes/ALGOS/tropical_map_belief.py
//! (batch7 lane X). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave153: extended invisible set (variation selectors incl.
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
/// Wave153: name the actual JSON shape; missing vs null vs mistyped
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
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
fn clean_name(name: &str) -> Result<(), OrganelleError> {
    if name.is_empty()
        || name.trim() != name
        || name.contains('|')
        || name.len() > 4096
        || name.chars().any(is_invisible)
    {
        return Err(err(
            "node names must be non-blank, unpadded, without '|', no invisible/control",
        ));
    }
    Ok(())
}
fn check_tropical(vals: &[f64]) -> Result<(), OrganelleError> {
    // +inf/NaN would serialize as null, indistinguishable from -inf encoding.
    if vals.iter().any(|v| v.is_nan() || *v == f64::INFINITY) {
        return Err(err("tropical result overflowed to +inf/NaN"));
    }
    Ok(())
}
fn check_prob_list(vals: &[f64], key: &str) -> Result<(), OrganelleError> {
    if vals.iter().any(|v| !(0.0..=1.0).contains(v)) {
        return Err(err(format!("{key} entries must be in [0,1]")));
    }
    Ok(())
}
#[allow(dead_code)]
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 round silently through as_f64; compare magnitude first.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i < -9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                err(format!(
                    "{key}[{i}] must be a finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    str_list_named(v, "value")
}
fn str_list_named(v: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{key}[{i}] must be a string, got {}", shape(x))))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

use std::collections::BTreeMap;
// -inf encoded as JSON null on input and output.
fn f64_list_inf_named(v: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err("array exceeds 100000 entries"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.is_null() {
                Ok(f64::NEG_INFINITY)
            } else {
                exact_f64(x).ok_or_else(|| {
                    err(format!(
                        "{key}[{i}] must be a finite number or null, got {}",
                        shape(x)
                    ))
                })
            }
        })
        .collect()
}
fn matrix_inf_named(v: &Value, key: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?;
    if arr.len() > 512 {
        return Err(err("matrix exceeds 512 rows"));
    }
    let m: Vec<Vec<f64>> = arr
        .iter()
        .enumerate()
        .map(|(i, r)| f64_list_inf_named(r, &format!("{key}[{i}]")))
        .collect::<Result<_, _>>()?;
    if m.iter().any(|r| r.len() > 512) {
        return Err(err("matrix exceeds 512 columns"));
    }
    Ok(m)
}
fn json_inf(v: &[f64]) -> Value {
    serde_json::json!(v
        .iter()
        .map(|x| if x.is_finite() {
            serde_json::json!(nz(*x))
        } else {
            Value::Null
        })
        .collect::<Vec<_>>())
}
fn t_matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| {
                    row.iter()
                        .zip(b)
                        .map(|(x, brow)| x + brow[j])
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect()
        })
        .collect()
}
type NodePositions = BTreeMap<String, (f64, f64)>;

fn nodes_of(input: &Value) -> Result<(Vec<String>, NodePositions), OrganelleError> {
    let nodes_v = field(input, "nodes")?;
    let obj = nodes_v
        .as_object()
        .ok_or_else(|| err(format!("nodes must be an object, got {}", shape(nodes_v))))?;
    if obj.is_empty() || obj.len() > 512 {
        return Err(err("nodes must have 1..=512 entries"));
    }
    let mut nodes = BTreeMap::new();
    for (k, v) in obj {
        clean_name(k)?;
        let p = f64_list(v)?;
        if p.len() != 2 {
            return Err(err("node position must be [x, y]"));
        }
        nodes.insert(k.clone(), (p[0], p[1]));
    }
    let order = if input.get("node_order").is_some() {
        let order = str_list_named(&input["node_order"], "node_order")?;
        let mut seen = std::collections::HashSet::new();
        for name in &order {
            clean_name(name)?;
            if !seen.insert(name.clone()) || !nodes.contains_key(name) {
                return Err(err("node_order must list each node exactly once"));
            }
        }
        if order.len() != nodes.len() {
            return Err(err("node_order must list each node exactly once"));
        }
        order
    } else {
        nodes.keys().cloned().collect()
    };
    Ok((order, nodes))
}
fn edges_of(input: &Value, nodes: &NodePositions) -> Result<Vec<(String, String)>, OrganelleError> {
    let edges_v = field(input, "edges")?;
    let arr = edges_v
        .as_array()
        .ok_or_else(|| err(format!("edges must be an array, got {}", shape(edges_v))))?;
    if arr.len() > 100_000 {
        return Err(err("edges exceeds 100000"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (ei, e) in arr.iter().enumerate() {
        let p = str_list_named(e, &format!("edges[{ei}]"))?;
        if p.len() != 2 {
            return Err(err("edges are [a, b]"));
        }
        clean_name(&p[0])?;
        clean_name(&p[1])?;
        if p[0] == p[1] {
            return Err(err("self-loop edges not allowed"));
        }
        if !nodes.contains_key(&p[0]) || !nodes.contains_key(&p[1]) {
            return Err(err("edge endpoint not in nodes"));
        }
        let key = if p[0] < p[1] {
            (p[0].clone(), p[1].clone())
        } else {
            (p[1].clone(), p[0].clone())
        };
        if !seen.insert(key) {
            return Err(err("duplicate edges not allowed"));
        }
        if !length(nodes[&p[0]], nodes[&p[1]]).is_finite() {
            return Err(err("edge length not finite"));
        }
        out.push((p[0].clone(), p[1].clone()));
    }
    Ok(out)
}
fn root_of(input: &Value, nodes: &NodePositions) -> Result<String, OrganelleError> {
    let root = text_of(input, "root")?;
    clean_name(&root)?;
    if !nodes.contains_key(&root) {
        return Err(err("root not in nodes"));
    }
    Ok(root)
}
fn length(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn propagation(
    order: &[String],
    nodes: &BTreeMap<String, (f64, f64)>,
    edges: &[(String, String)],
    init: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    let n = order.len();
    let index: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut a = vec![vec![f64::NEG_INFINITY; n]; n];
    for (u, v) in edges {
        let w = -length(nodes[u], nodes[v]);
        a[index[u.as_str()]][index[v.as_str()]] = w;
        a[index[v.as_str()]][index[u.as_str()]] = w;
    }
    let mut belief = vec![f64::NEG_INFINITY; n];
    for (name, v) in init {
        belief[index[name.as_str()]] = *v;
    }
    let b = belief.clone();
    for _ in 0..n.saturating_sub(1) {
        let col: Vec<Vec<f64>> = belief.iter().map(|v| vec![*v]).collect();
        let prop = t_matmul(&a, &col);
        belief = b.iter().zip(&prop).map(|(bi, pi)| bi.max(pi[0])).collect();
    }
    order
        .iter()
        .enumerate()
        .map(|(i, name)| (name.clone(), belief[i]))
        .collect()
}
fn posterior_of(p: f64, l: f64, fp: f64) -> f64 {
    // Log-odds form: l*p underflows to 0 for subnormal prior/likelihood
    // (posterior was reported 0 even with fp=0, where it is exactly 1).
    if p == 0.0 || l == 0.0 {
        return 0.0;
    }
    if p == 1.0 || fp == 0.0 {
        return 1.0;
    }
    let lo = l.ln() + p.ln() - fp.ln() - (1.0 - p).ln();
    if lo >= 0.0 {
        1.0 / (1.0 + (-lo).exp())
    } else {
        let e = lo.exp();
        e / (1.0 + e)
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "t_ops" => {
            check_fields(input, &["A", "B", "coeffs", "x"])?;
            let a = matrix_inf_named(field(input, "A")?, "A")?;
            let b = matrix_inf_named(field(input, "B")?, "B")?;
            let coeffs = f64_list_inf_named(field(input, "coeffs")?, "coeffs")?;
            let xs = f64_list_inf_named(field(input, "x")?, "x")?;
            if a.is_empty()
                || a.iter().any(|r| r.is_empty() || r.len() != a[0].len())
                || b.len() != a.len()
                || b.iter().zip(&a).any(|(rb, ra)| rb.len() != ra.len())
            {
                return Err(err(
                    "A and B must be non-empty rectangular matrices of equal shape",
                ));
            }
            if coeffs.is_empty() || xs.is_empty() {
                return Err(err("coeffs and x must be non-empty"));
            }
            if coeffs.len().saturating_mul(xs.len()) > 1_000_000 {
                return Err(err("coeffs*x work exceeds 1000000"));
            }
            if a.len()
                .saturating_mul(a[0].len())
                .saturating_mul(b[0].len())
                > 33_554_432
            {
                return Err(err("t_matmul work exceeds budget"));
            }
            let poly: Vec<f64> = xs
                .iter()
                .map(|x| {
                    coeffs
                        .iter()
                        .enumerate()
                        // Wave153: 0 * -inf = NaN dropped the constant term.
                        .map(|(i, c)| if i == 0 { *c } else { c + i as f64 * x })
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect();
            let flat_a: Vec<f64> = a.iter().flatten().cloned().collect();
            let flat_b: Vec<f64> = b.iter().flatten().cloned().collect();
            let t_add: Vec<f64> = flat_a.iter().zip(&flat_b).map(|(x, y)| x.max(*y)).collect();
            let t_mul: Vec<f64> = flat_a.iter().zip(&flat_b).map(|(x, y)| x + y).collect();
            let t_mm = t_matmul(&a, &b);
            check_tropical(&t_add)?;
            check_tropical(&t_mul)?;
            check_tropical(&poly)?;
            for row in &t_mm {
                check_tropical(row)?;
            }
            Ok(serde_json::json!({
                "t_add": json_inf(&t_add),
                "t_mul": json_inf(&t_mul),
                "t_matmul": t_mm.iter().map(|r| json_inf(r)).collect::<Vec<_>>(),
                "t_polyval": json_inf(&poly)}))
        }
        "tree_metrics" => {
            check_fields(input, &["nodes", "edges", "root", "node_order"])?;
            let (order, nodes) = nodes_of(input)?;
            let edges = edges_of(input, &nodes)?;
            if edges.len() + 1 != order.len() {
                return Err(err("tree must have exactly n-1 edges"));
            }
            let root = root_of(input, &nodes)?;
            let mut adj: BTreeMap<String, Vec<String>> =
                order.iter().map(|n| (n.clone(), Vec::new())).collect();
            let mut edge_len: BTreeMap<(String, String), f64> = BTreeMap::new();
            for (a, b) in &edges {
                adj.get_mut(a).unwrap().push(b.clone());
                adj.get_mut(b).unwrap().push(a.clone());
                edge_len.insert((a.clone(), b.clone()), length(nodes[a], nodes[b]));
            }
            let mut dist: BTreeMap<String, f64> = BTreeMap::new();
            dist.insert(root.clone(), 0.0);
            let mut stack = vec![root];
            while let Some(cur) = stack.pop() {
                for nxt in adj[&cur].clone() {
                    if !dist.contains_key(&nxt) {
                        let key = if edge_len.contains_key(&(cur.clone(), nxt.clone())) {
                            (cur.clone(), nxt.clone())
                        } else {
                            (nxt.clone(), cur.clone())
                        };
                        let d = dist[&cur] + edge_len[&key];
                        dist.insert(nxt.clone(), d);
                        stack.push(nxt);
                    }
                }
            }
            if dist.len() != order.len() || dist.values().any(|d| !d.is_finite()) {
                return Err(err("tree must be connected with finite distances"));
            }
            let dist: BTreeMap<String, f64> = dist.into_iter().map(|(k, v)| (k, nz(v))).collect();
            let el: serde_json::Map<String, Value> = edge_len
                .iter()
                .map(|((a, b), v)| (format!("{a}|{b}"), serde_json::json!(v)))
                .collect();
            Ok(serde_json::json!({"adj": adj, "edge_len": el, "dist": dist}))
        }
        "bayes" => {
            check_fields(
                input,
                &["prior", "likelihood", "false_positive", "log_vals"],
            )?;
            let prior = f64_list_named(field(input, "prior")?, "prior")?;
            let likelihood = f64_list_named(field(input, "likelihood")?, "likelihood")?;
            let fp = num(input, "false_positive")?;
            if prior.is_empty() || prior.len() != likelihood.len() || prior.len() > 100_000 {
                return Err(err(
                    "prior/likelihood must be non-empty, equal length, <= 100000",
                ));
            }
            check_prob_list(&prior, "prior")?;
            check_prob_list(&likelihood, "likelihood")?;
            check_prob_list(&[fp], "false_positive")?;
            let marginal: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .map(|(p, l)| l * p + fp * (1.0 - p))
                .collect();
            let posterior: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .map(|(p, l)| posterior_of(*p, *l, fp))
                .collect();
            let entropy: f64 = -posterior
                .iter()
                .map(|p| {
                    let c = p.clamp(1e-12, 1.0);
                    c * c.ln()
                })
                .sum::<f64>();
            let log_vals = f64_list_inf_named(field(input, "log_vals")?, "log_vals")?;
            if log_vals.is_empty() || log_vals.iter().all(|v| !v.is_finite()) {
                return Err(err("log_vals must contain a finite value"));
            }
            let mx = log_vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let unnorm: Vec<f64> = log_vals.iter().map(|v| (v - mx).exp()).collect();
            let total: f64 = unnorm.iter().sum();
            let probs: Vec<f64> = if total > 0.0 {
                unnorm.iter().map(|v| v / total).collect()
            } else {
                vec![0.0; unnorm.len()]
            };
            if !entropy.is_finite()
                || marginal
                    .iter()
                    .chain(&posterior)
                    .chain(&probs)
                    .any(|v| !v.is_finite())
            {
                return Err(err("bayes result not finite"));
            }
            let nz_list = |vals: &[f64]| vals.iter().map(|v| nz(*v)).collect::<Vec<_>>();
            Ok(serde_json::json!({"marginal": nz_list(&marginal),
                "posterior": nz_list(&posterior), "entropy": nz(entropy),
                "log_to_prob": nz_list(&probs)}))
        }
        "tropical_bayes_log" => {
            check_fields(input, &["prior_log", "likelihood_log", "false_pos_log"])?;
            if input.get("false_pos_log").is_none() {
                return Err(err("false_pos_log: missing required field"));
            }
            let prior = f64_list_inf_named(field(input, "prior_log")?, "prior_log")?;
            let likelihood = f64_list_inf_named(field(input, "likelihood_log")?, "likelihood_log")?;
            if prior.is_empty() || prior.len() != likelihood.len() {
                return Err(err(
                    "prior_log/likelihood_log must be non-empty, equal length",
                ));
            }
            let fp = if input["false_pos_log"].is_null() {
                f64::NEG_INFINITY
            } else {
                num(input, "false_pos_log")?
            };
            let ll_true: Vec<f64> = prior.iter().zip(&likelihood).map(|(p, l)| p + l).collect();
            // source: ll_false = t_mul(t_add(prior_log, -inf), fp) = prior+fp
            let ll_false: Vec<f64> = prior.iter().map(|p| p + fp).collect();
            let marginal: Vec<f64> = ll_true
                .iter()
                .zip(&ll_false)
                .map(|(a, b)| a.max(*b))
                .collect();
            let posterior: Vec<f64> = ll_true.iter().zip(&marginal).map(|(a, m)| a - m).collect();
            check_tropical(&ll_true)?;
            check_tropical(&ll_false)?;
            check_tropical(&marginal)?;
            check_tropical(&posterior)?;
            Ok(serde_json::json!({"posterior_log": json_inf(&posterior),
                "marginal_log": json_inf(&marginal)}))
        }
        "propagation" | "hybrid_score" => {
            if op == "propagation" {
                check_fields(
                    input,
                    &["nodes", "edges", "root", "node_order", "init_log_belief"],
                )?;
            } else {
                check_fields(
                    input,
                    &[
                        "nodes",
                        "edges",
                        "root",
                        "node_order",
                        "prior",
                        "likelihood",
                        "false_positive",
                    ],
                )?;
            }
            let (order, nodes) = nodes_of(input)?;
            let edges = edges_of(input, &nodes)?;
            let root = root_of(input, &nodes)?;
            if op == "propagation" {
                let init_v = field(input, "init_log_belief")?;
                let obj = init_v.as_object().ok_or_else(|| {
                    err(format!(
                        "init_log_belief must be an object, got {}",
                        shape(init_v)
                    ))
                })?;
                let mut init = BTreeMap::new();
                for (k, v) in obj {
                    clean_name(k)?;
                    if !nodes.contains_key(k) {
                        return Err(err("init_log_belief key not in nodes"));
                    }
                    let val = if v.is_null() {
                        f64::NEG_INFINITY
                    } else {
                        v.as_f64()
                            .filter(|f| f.is_finite())
                            .ok_or_else(|| err("init_log_belief values must be finite or null"))?
                    };
                    init.insert(k.clone(), val);
                }
                let belief = propagation(&order, &nodes, &edges, &init);
                check_tropical(&belief.values().cloned().collect::<Vec<_>>())?;
                let out: serde_json::Map<String, Value> = belief
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            if v.is_finite() {
                                serde_json::json!(nz(*v))
                            } else {
                                Value::Null
                            },
                        )
                    })
                    .collect();
                return Ok(serde_json::json!({"belief_log": out}));
            }
            let prior = f64_list_named(field(input, "prior")?, "prior")?;
            let likelihood = f64_list_named(field(input, "likelihood")?, "likelihood")?;
            let fp = num(input, "false_positive")?;
            if prior.is_empty() || prior.len() != likelihood.len() || prior.len() > 100_000 {
                return Err(err(
                    "prior/likelihood must be non-empty, equal length, <= 100000",
                ));
            }
            check_prob_list(&prior, "prior")?;
            check_prob_list(&likelihood, "likelihood")?;
            check_prob_list(&[fp], "false_positive")?;
            let posterior: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .map(|(p, l)| posterior_of(*p, *l, fp))
                .collect();
            let entropy: f64 = -posterior
                .iter()
                .map(|p| {
                    let c = p.clamp(1e-12, 1.0);
                    c * c.ln()
                })
                .sum::<f64>();
            let argmax = posterior
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap()
                .0;
            let init_val = if prior.len() == 1 {
                prior[0]
            } else {
                prior[argmax]
            };
            let mut init = BTreeMap::new();
            init.insert(root, init_val.ln());
            let belief_log = propagation(&order, &nodes, &edges, &init);
            let total: f64 = belief_log.values().map(|v| v.exp()).sum();
            let expected_cost: f64 = -belief_log
                .values()
                .map(|v| (v.exp() / total) * v)
                .sum::<f64>();
            let alpha = 0.5;
            let score = alpha * entropy + (1.0 - alpha) * expected_cost;
            let node_scores: serde_json::Map<String, Value> = belief_log
                .iter()
                .map(|(n, v)| {
                    (
                        n.clone(),
                        serde_json::json!(alpha * -posterior[argmax].ln() + (1.0 - alpha) * -v),
                    )
                })
                .collect();
            if !score.is_finite()
                || !entropy.is_finite()
                || !expected_cost.is_finite()
                || node_scores
                    .values()
                    .any(|v| v.as_f64().is_none_or(|f| !f.is_finite()))
            {
                return Err(err("hybrid score not finite"));
            }
            Ok(serde_json::json!({"score": nz(score),
                "node_scores": node_scores, "entropy": nz(entropy),
                "expected_cost": nz(expected_cost)}))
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
        name: "tropical-belief".to_string(),
        codon: "mb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference tropical MAP belief organelle (ALGOS tropical_map_belief.py port); node names non-blank unpadded <=4096 no invisible/control; prior/likelihood in [0,1]; coeffs/x null=-inf; false_positive in [0,1]"
            .to_string(),
        contracts: vec![
            Contract {
                op: "t_ops".to_string(),
                description: "t_add/t_mul/t_matmul/t_polyval (null=-inf)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"A":{"type":"array","items":{"type":"array","items":{},"maxItems":512},"maxItems":512},"B":{"type":"array","items":{"type":"array","items":{},"maxItems":512},"maxItems":512},"coeffs":{"type":"array","items":{},"maxItems":100000},"x":{"type":"array","items":{},"maxItems":100000}},"required":["A","B","coeffs","x"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "tree_metrics".to_string(),
                description: "Adjacency, edge lengths, distances".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","maxLength":4096}},"maxItems":100000},"root":{"type":"string","maxLength":4096},"node_order":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":512}},"required":["nodes","edges","root"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bayes".to_string(),
                description: "Marginal/update/entropy/log_to_prob".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"prior":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"maxItems":100000},"likelihood":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"maxItems":100000},"false_positive":{"type":"number","minimum":0,"maximum":1},"log_vals":{"type":"array","items":{},"maxItems":100000}},"required":["prior","likelihood","false_positive","log_vals"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "tropical_bayes_log".to_string(),
                description: "Tropical Bayes update in log space".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"prior_log":{"type":"array","items":{},"maxItems":100000},"likelihood_log":{"type":"array","items":{},"maxItems":100000},"false_pos_log":{}},"required":["prior_log","likelihood_log","false_pos_log"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "propagation".to_string(),
                description: "Tropical tree propagation".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","maxLength":4096}},"maxItems":100000},"root":{"type":"string","maxLength":4096},"node_order":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":512},"init_log_belief":{"type":"object","additionalProperties":{}}},"required":["nodes","edges","root","init_log_belief"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hybrid_score".to_string(),
                description: "Hybrid decision score".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"nodes":{"type":"object","additionalProperties":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}},"edges":{"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","maxLength":4096}},"maxItems":100000},"root":{"type":"string","maxLength":4096},"node_order":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":512},"prior":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"maxItems":100000},"likelihood":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"maxItems":100000},"false_positive":{"type":"number","minimum":0,"maximum":1}},"required":["nodes","edges","root","prior","likelihood","false_positive"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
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
