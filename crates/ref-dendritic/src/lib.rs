//! ref-dendritic (codon `dn`) — exact port of
//! remote-migrations/diogenes/ALGOS/dendritic_compartment.py
//! (batch8 lane Z). ReadOnly, Proven.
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

/// Wave152: extended invisible set (variation selectors incl.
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
/// Wave152: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn exact_f64(v: &Value) -> Option<f64> {
    // Integer magnitude compared before conversion: beyond 2^53 as_f64 rounds.
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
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
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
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

fn unit(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = num(input, key)?;
    if !(0.0..=1.0).contains(&v) {
        return Err(err(format!("{key} must be in [0,1]")));
    }
    Ok(v)
}
fn nonneg_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    let v = num_or(input, key, default)?;
    if v < 0.0 {
        return Err(err(format!("{key} must be >= 0")));
    }
    Ok(v)
}
fn finite(v: f64, what: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(err(format!("{what} not finite")))
    }
}

fn gates(v: f64) -> [f64; 6] {
    let dv_m = v + 40.0;
    let alpha_m = if dv_m.abs() < 1e-7 {
        1.0
    } else {
        0.1 * dv_m / (1.0 - (-dv_m / 10.0).exp())
    };
    let beta_m = 4.0 * (-(v + 65.0) / 18.0).exp();
    let alpha_h = 0.07 * (-(v + 65.0) / 20.0).exp();
    let beta_h = 1.0 / (1.0 + (-(v + 35.0) / 10.0).exp());
    let dv_n = v + 55.0;
    let alpha_n = if dv_n.abs() < 1e-7 {
        0.1
    } else {
        0.01 * dv_n / (1.0 - (-dv_n / 10.0).exp())
    };
    let beta_n = 0.125 * (-(v + 65.0) / 80.0).exp();
    [alpha_m, beta_m, alpha_h, beta_h, alpha_n, beta_n]
}
#[allow(clippy::too_many_arguments)]
fn step(
    v: f64,
    m: f64,
    h: f64,
    n: f64,
    adj: &[(f64, f64)],
    i_syn: f64,
    c_m: f64,
    g_l: f64,
    e_l: f64,
    dt: f64,
) -> (f64, [f64; 3]) {
    let [am, bm, ah, bh, an, bn] = gates(v);
    let i_na = 120.0 * m.powi(3) * h * (v - 50.0);
    let i_k = 36.0 * n.powi(4) * (v - (-77.0));
    let i_l = g_l * (v - e_l);
    let i_axial_direct: f64 = adj.iter().map(|(vj, g)| g * (vj - v)).sum();
    let i_axial = if i_axial_direct.is_finite() {
        i_axial_direct
    } else {
        // Scaled fallback: partial sums overflow under cancellation
        // although the total is finite. Halved diffs avoid diff overflow.
        let g_max = adj.iter().map(|(_, g)| g.abs()).fold(0.0f64, f64::max);
        let d_max = adj
            .iter()
            .map(|(vj, _)| (vj / 2.0 - v / 2.0).abs())
            .fold(0.0f64, f64::max);
        if g_max == 0.0 || d_max == 0.0 {
            0.0
        } else {
            let scaled: f64 = adj
                .iter()
                .map(|(vj, g)| (g / g_max) * ((vj / 2.0 - v / 2.0) / d_max))
                .sum();
            // Multiply back smallest factor first.
            let (lo, hi) = if g_max < d_max {
                (g_max, d_max)
            } else {
                (d_max, g_max)
            };
            scaled * lo * hi * 2.0
        }
    };
    let dv = (-(i_na + i_k + i_l) + i_axial + i_syn) / c_m;
    (
        v + dt * dv,
        [
            (m + dt * (am * (1.0 - m) - bm * m)).clamp(0.0, 1.0),
            (h + dt * (ah * (1.0 - h) - bh * h)).clamp(0.0, 1.0),
            (n + dt * (an * (1.0 - n) - bn * n)).clamp(0.0, 1.0),
        ],
    )
}

fn invisible(c: char) -> bool {
    is_invisible(c)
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "currents" => {
            check_fields(
                input,
                &[
                    "V", "m", "h", "n", "g_Na", "g_K", "g_L", "E_Na", "E_K", "E_L",
                ],
            )?;
            // Optionals first: mistyped conductances/reversals were masked
            // by malformed required gating values.
            let (g_na, g_k, g_l) = (
                nonneg_or(input, "g_Na", 120.0)?,
                nonneg_or(input, "g_K", 36.0)?,
                nonneg_or(input, "g_L", 0.3)?,
            );
            let (e_na, e_k, e_l) = (
                num_or(input, "E_Na", 50.0)?,
                num_or(input, "E_K", -77.0)?,
                num_or(input, "E_L", -54.4)?,
            );
            let v = num(input, "V")?;
            // Factored fallback: (V - E) can overflow although the current
            // is finite when the coefficient is tiny (or zero).
            let current = |coeff: f64, e: f64| -> f64 {
                let direct = coeff * (v - e);
                if direct.is_finite() {
                    direct
                } else {
                    coeff * (v / 2.0 - e / 2.0) * 2.0
                }
            };
            Ok(serde_json::json!({
                "I_Na": nz(finite(current(g_na * unit(input, "m")?.powi(3)
                    * unit(input, "h")?, e_na), "I_Na")?),
                "I_K": nz(finite(current(g_k * unit(input, "n")?.powi(4), e_k), "I_K")?),
                "I_L": nz(finite(current(g_l, e_l), "I_L")?)}))
        }
        "gates" => {
            check_fields(input, &["V"])?;
            let g = gates(num(input, "V")?);
            for rate in g {
                finite(rate, "gate rate")?;
            }
            Ok(serde_json::json!({"alpha_m": nz(g[0]), "beta_m": nz(g[1]),
                "alpha_h": nz(g[2]), "beta_h": nz(g[3]),
                "alpha_n": nz(g[4]), "beta_n": nz(g[5])}))
        }
        "step" => {
            check_fields(
                input,
                &["V", "gating", "adj_V", "I_syn", "C_m", "dt", "g_L", "E_L"],
            )?;
            let c_m = num_or(input, "C_m", 1.0)?;
            if c_m <= 0.0 {
                return Err(err("C_m must be > 0"));
            }
            let dt = num_or(input, "dt", 0.025)?;
            if dt <= 0.0 {
                return Err(err("dt must be > 0"));
            }
            let g_l = nonneg_or(input, "g_L", 0.3)?;
            let e_l = num_or(input, "E_L", -65.0)?;
            if input["adj_V"].as_array().is_some_and(|a| a.len() > 100_000) {
                return Err(err("adj_V capped at 100000"));
            }
            let adj_arr = field(input, "adj_V")?.as_array().ok_or_else(|| {
                err(format!(
                    "adj_V must be an array, got {}",
                    shape(&input["adj_V"])
                ))
            })?;
            let adj: Vec<(f64, f64)> = adj_arr
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let pair = p.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                        err(format!("adj_V[{i}] must be [V, g], got {}", shape(p)))
                    })?;
                    let vj = exact_f64(&pair[0]).ok_or_else(|| {
                        err(format!(
                            "adj_V[{i}][0] must be a finite number, got {}",
                            shape(&pair[0])
                        ))
                    })?;
                    let gj = exact_f64(&pair[1]).filter(|f| *f >= 0.0).ok_or_else(|| {
                        err(format!(
                            "adj_V[{i}][1] must be finite >= 0, got {}",
                            shape(&pair[1])
                        ))
                    })?;
                    Ok((vj, gj))
                })
                .collect::<Result<_, OrganelleError>>()?;
            let gating = field(input, "gating")?;
            check_fields_named(gating, &["m", "h", "n"], "gating")?;
            let (v_new, g) = step(
                num(input, "V")?,
                unit(gating, "m")?,
                unit(gating, "h")?,
                unit(gating, "n")?,
                &adj,
                num(input, "I_syn")?,
                c_m,
                g_l,
                e_l,
                dt,
            );
            Ok(serde_json::json!({"V_new": nz(finite(v_new, "V_new")?),
                "gating": {"m": nz(g[0]), "h": nz(g[1]), "n": nz(g[2])}}))
        }
        "simulate" => {
            check_fields(input, &["node_order", "adj", "V0", "I_syn", "dt", "T"])?;
            let dt = num_or(input, "dt", 0.025)?;
            if dt <= 0.0 {
                return Err(err("dt must be > 0"));
            }
            let total_t = num_or(input, "T", 100.0)?;
            if total_t < 0.0 {
                return Err(err("T must be >= 0"));
            }
            // Borrowed identity budget before cloning node names.
            let node_arr = field(input, "node_order")?.as_array().ok_or_else(|| {
                err(format!(
                    "node_order must be an array, got {}",
                    shape(&input["node_order"])
                ))
            })?;
            if node_arr.is_empty() || node_arr.len() > 100_000 {
                return Err(err(
                    "node_order must be 1..=100000 non-blank unpadded names",
                ));
            }
            let mut total_chars = 0usize;
            for (i, x) in node_arr.iter().enumerate() {
                let n = x.as_str().ok_or_else(|| {
                    err(format!(
                        "node_order[{i}] must be a string, got {}",
                        shape(x)
                    ))
                })?;
                if n.trim().is_empty()
                    || n.trim() != n
                    || n.chars().count() > 4096
                    || n.chars().any(invisible)
                {
                    return Err(err(
                        "node_order names must be non-blank unpadded, at most 4096 chars, no controls",
                    ));
                }
                total_chars = total_chars.saturating_add(n.chars().count());
                if total_chars > 1_000_000 {
                    return Err(err("node_order total chars exceeds 1000000"));
                }
            }
            let nodes = str_list(&input["node_order"])?;
            let node_set: std::collections::HashSet<&str> =
                nodes.iter().map(|n| n.as_str()).collect();
            if node_set.len() != nodes.len() {
                return Err(err("node_order entries must be unique"));
            }
            let steps_f = total_t / dt;
            if !steps_f.is_finite() || steps_f > 1_000_000.0 {
                return Err(err("simulation step count too large"));
            }
            // 0.3/0.1 = 2.999... truncated to 2 steps.
            let rounded = steps_f.round();
            // Wave152: non-multiple T/dt truncated silently; the
            // trace ended before T (or never moved when T < dt).
            if (steps_f - rounded).abs() >= 1e-9 {
                return Err(err("T must be an integer multiple of dt"));
            }
            let n_steps = rounded as usize;
            if nodes.len().saturating_mul(n_steps + 1) > 1_000_000 {
                return Err(err("simulation trace elements capped at 1000000"));
            }
            for key in ["adj", "V0", "I_syn"] {
                if let Some(v) = input.get(key) {
                    let o = v
                        .as_object()
                        .ok_or_else(|| err(format!("{key} must be an object, got {}", shape(v))))?;
                    // Typo'd node keys were silently ignored (defaults used).
                    for k in o.keys() {
                        if !node_set.contains(k.as_str()) {
                            return Err(err(format!("{key} key is not a node")));
                        }
                    }
                }
            }
            // Validate adjacency and synaptic series upfront: entries past
            // the horizon (or all of them at T=0) were never read.
            let mut adj_map: std::collections::BTreeMap<String, Vec<(String, f64)>> =
                Default::default();
            for node in &nodes {
                let mut list = Vec::new();
                if let Some(a) = input["adj"].get(node) {
                    let a = a
                        .as_array()
                        .ok_or_else(|| err("adj entries must be arrays"))?;
                    let mut seen_nb = std::collections::HashSet::new();
                    for pair_v in a {
                        let pair = pair_v
                            .as_array()
                            .filter(|x| x.len() == 2)
                            .ok_or_else(|| err("adj entries must be [node, g]"))?;
                        let nb = pair[0]
                            .as_str()
                            .ok_or_else(|| err("adj neighbour must be a string"))?;
                        if nb == node {
                            return Err(err("adj self-loop rejected"));
                        }
                        if !node_set.contains(nb) {
                            return Err(err("unknown adj neighbour"));
                        }
                        if !seen_nb.insert(nb.to_string()) {
                            return Err(err("adj neighbours must be unique per node"));
                        }
                        let gj = exact_f64(&pair[1])
                            .filter(|f| *f >= 0.0)
                            .ok_or_else(|| err("adj g must be finite >= 0"))?;
                        list.push((nb.to_string(), gj));
                    }
                }
                adj_map.insert(node.clone(), list);
            }
            // Axial coupling is symmetric (build_linear emits both
            // directions); one-way/mismatched conductance coupled
            // only one compartment silently.
            for (node, list) in &adj_map {
                for (nb, g) in list {
                    let reciprocal = adj_map[nb].iter().any(|(back, g2)| back == node && g2 == g);
                    if !reciprocal {
                        return Err(err("adj must be symmetric with equal conductance"));
                    }
                }
            }
            let total_edges: usize = adj_map.values().map(|l| l.len()).sum();
            if n_steps.saturating_mul(nodes.len().saturating_add(total_edges)) > 10_000_000 {
                return Err(err("simulation work capped at 10000000"));
            }
            // Borrowed I_syn total-element budget before cloning series.
            if let Some(o) = input["I_syn"].as_object() {
                let total: usize = o
                    .values()
                    .map(|a| a.as_array().map_or(0, |a| a.len()))
                    .sum();
                if total > 1_000_000 {
                    return Err(err("I_syn total elements capped at 1000000"));
                }
            }
            let mut isyn_map: std::collections::BTreeMap<String, Vec<f64>> = Default::default();
            for node in &nodes {
                let mut series = Vec::new();
                if let Some(a) = input["I_syn"].get(node) {
                    let a = a
                        .as_array()
                        .ok_or_else(|| err("I_syn entries must be arrays"))?;
                    if a.len() > 1_000_000 {
                        return Err(err("I_syn series capped at 1000000"));
                    }
                    for x in a {
                        series
                            .push(exact_f64(x).ok_or_else(|| err("I_syn values must be finite"))?);
                    }
                }
                isyn_map.insert(node.clone(), series);
            }
            let mut v: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
            for n in &nodes {
                let v0 = match input["V0"].get(n) {
                    None => -65.0,
                    Some(x) => {
                        exact_f64(x).ok_or_else(|| err("V0 values must be finite numbers"))?
                    }
                };
                v.insert(n.clone(), v0);
            }
            let mut gating: std::collections::BTreeMap<String, [f64; 3]> = nodes
                .iter()
                .map(|n| {
                    let g = gates(v[n]);
                    (
                        n.clone(),
                        [
                            g[0] / (g[0] + g[1]),
                            g[2] / (g[2] + g[3]),
                            g[4] / (g[4] + g[5]),
                        ],
                    )
                })
                .collect();
            let mut traces: std::collections::BTreeMap<String, Vec<f64>> =
                nodes.iter().map(|n| (n.clone(), vec![nz(v[n])])).collect();
            for s in 0..n_steps {
                let v_prev = v.clone();
                for node in &nodes {
                    let adj: Vec<(f64, f64)> = adj_map[node]
                        .iter()
                        .map(|(nb, gj)| (v_prev[nb], *gj))
                        .collect();
                    let i_syn = isyn_map[node].get(s).copied().unwrap_or(0.0);
                    let g = gating[node];
                    let (v_new, g_new) = step(
                        v_prev[node],
                        g[0],
                        g[1],
                        g[2],
                        &adj,
                        i_syn,
                        1.0,
                        0.3,
                        -65.0,
                        dt,
                    );
                    finite(v_new, "V trace")?;
                    v.insert(node.clone(), v_new);
                    gating.insert(node.clone(), g_new);
                    traces.get_mut(node).unwrap().push(nz(v_new));
                }
            }
            Ok(serde_json::json!({"V_traces": traces, "n_steps": n_steps}))
        }
        "build_linear" => {
            check_fields(input, &["n_compartments", "g_axial"])?;
            let n_v = field(input, "n_compartments")?;
            let n = n_v.as_i64().ok_or_else(|| {
                err(format!(
                    "n_compartments must be an integer, got {}",
                    shape(n_v)
                ))
            })?;
            if !(0..=100_000).contains(&n) {
                return Err(err("n_compartments must be 0..100000"));
            }
            let g = nz(nonneg_or(input, "g_axial", 0.1)?);
            let mut adj = serde_json::Map::new();
            for i in 0..n {
                let mut nbs = Vec::new();
                if i > 0 {
                    nbs.push(serde_json::json!([i - 1, g]));
                }
                if i < n - 1 {
                    nbs.push(serde_json::json!([i + 1, g]));
                }
                adj.insert(i.to_string(), Value::Array(nbs));
            }
            Ok(serde_json::json!({"adj": Value::Object(adj)}))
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
        name: "dendritic".to_string(),
        codon: "dn".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference dendritic compartment HH organelle (ALGOS dendritic_compartment.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "currents".to_string(),
                description: "Na/K/leak currents; m/h/n in [0, 1]; node_order names non-blank unpadded <=4096 no invisible/control; T integer multiple of dt; n_compartments integer in [0, 100000]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["V","m","h","n"],"properties":{"V":{"type":"number"},"m":{"type":"number","minimum":0,"maximum":1},"h":{"type":"number","minimum":0,"maximum":1},"n":{"type":"number","minimum":0,"maximum":1},"g_Na":{"type":"number","minimum":0,"default":120.0},"g_K":{"type":"number","minimum":0,"default":36.0},"g_L":{"type":"number","minimum":0,"default":0.3},"E_Na":{"type":"number","default":50.0},"E_K":{"type":"number","default":-77.0},"E_L":{"type":"number","default":-54.4}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "gates".to_string(),
                description: "Alpha/beta gate rates".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["V"],"properties":{"V":{"type":"number"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One compartment Euler step".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["V","gating","adj_V","I_syn"],"properties":{"V":{"type":"number"},"gating":{"type":"object","additionalProperties":false,"required":["m","h","n"],"properties":{"m":{"type":"number","minimum":0,"maximum":1},"h":{"type":"number","minimum":0,"maximum":1},"n":{"type":"number","minimum":0,"maximum":1}}},"adj_V":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"I_syn":{"type":"number"},"C_m":{"type":"number","default":1.0},"dt":{"type":"number","default":0.025},"g_L":{"type":"number","minimum":0,"default":0.3},"E_L":{"type":"number","default":-65.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "simulate".to_string(),
                description: "Tree simulation traces".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["node_order"],"properties":{"node_order":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","maxLength":4096}},"adj":{"type":"object"},"V0":{"type":"object"},"I_syn":{"type":"object"},"dt":{"type":"number","default":0.025},"T":{"type":"number","minimum":0,"default":100.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "build_linear".to_string(),
                description: "Linear dendrite adjacency".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n_compartments"],"properties":{"n_compartments":{"type":"integer","minimum":0,"maximum":100000},"g_axial":{"type":"number","minimum":0,"default":0.1}}}),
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
