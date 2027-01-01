//! ref-ssim-vfe (codon `sv`) — exact port of
//! remote-migrations/diogenes/ALGOS/ssim_vfe.py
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
fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn finite(x: f64, what: &str) -> Result<f64, OrganelleError> {
    if x.is_finite() {
        Ok(nz(x))
    } else {
        Err(err(format!("{what} not finite")))
    }
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 entries")));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v.as_array().ok_or_else(|| {
        err(format!(
            "{name} must be a matrix (array of number arrays), got {}",
            shape(v)
        ))
    })?;
    if rows.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    let mut total = 0usize;
    for (i, r) in rows.iter().enumerate() {
        let r = r
            .as_array()
            .ok_or_else(|| err(format!("{name}[{i}] must be an array, got {}", shape(r))))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err(format!("{name} exceeds 100000 elements")));
        }
    }
    rows.iter()
        .enumerate()
        .map(|(i, r)| f64_list_named(r, &format!("{name}[{i}]")))
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
            shape(v)
        ))
    })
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
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 rows"));
    }
    let mut total = 0usize;
    for r in rows {
        total += r.as_array().map_or(0, |a| a.len());
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    rows.iter().map(f64_list).collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("string array required"))?;
    if a.len() > 100_000 {
        return Err(err("string array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            x.as_str()
                .filter(|s| s.chars().count() <= 1_000_000)
                .map(String::from)
                .ok_or_else(|| err("string array required (each <= 1000000 chars)"))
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

fn sum_ascending(mut terms: Vec<f64>) -> f64 {
    // Wave113: input-order summation lost small genuine terms after a
    // huge one (KL term 2^55 then 100 terms of 1).
    terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
    terms.iter().sum()
}
fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    // Wave113: termwise overflow gave inf + -inf = NaN although the
    // dot is finite (A row [1e308,1e308], mu [1,-1] -> 0).
    let terms: Vec<f64> = a.iter().zip(b).map(|(x, y)| x * y).collect();
    if terms.iter().all(|t| t.is_finite()) {
        return sum_ascending(terms);
    }
    let sa = a.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
    let sb = b.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
    if sa == 0.0 || sb == 0.0 {
        return 0.0;
    }
    let scaled = sum_ascending(a.iter().zip(b).map(|(x, y)| (x / sa) * (y / sb)).collect());
    (scaled * sa) * sb
}
fn ssim(x: &[f64], y: &[f64], dynamic_range: f64, k1: f64, k2: f64) -> Result<f64, OrganelleError> {
    if x.len() != y.len() {
        return Err(err("samples must have equal length"));
    }
    if x.is_empty() {
        return Err(err("samples must not be empty"));
    }
    if dynamic_range <= 0.0 || k1 < 0.0 || k2 < 0.0 {
        return Err(err("dynamic_range > 0 and k1, k2 >= 0 required"));
    }
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let vx = x.iter().map(|v| (v - mx).powi(2)).sum::<f64>() / n;
    let vy = y.iter().map(|v| (v - my).powi(2)).sum::<f64>() / n;
    let cov = x
        .iter()
        .zip(y)
        .map(|(a, b)| (a - mx) * (b - my))
        .sum::<f64>()
        / n;
    let c1 = (k1 * dynamic_range).powi(2);
    let c2 = (k2 * dynamic_range).powi(2);
    let direct =
        ((2.0 * mx * my + c1) * (2.0 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2));
    if direct.is_finite() {
        return finite(direct, "ssim");
    }
    // Wave149: tiny samples/dynamic_range underflowed every square to
    // 0/0 although SSIM is scale-invariant; rescale only in the
    // underflow regime (huge-sample rejection is pinned semantics).
    let scale = x.iter().chain(y).fold(dynamic_range, |m, v| m.max(v.abs()));
    if scale > 0.0 && scale < 1.0 {
        let xs: Vec<f64> = x.iter().map(|v| v / scale).collect();
        let ys: Vec<f64> = y.iter().map(|v| v / scale).collect();
        return ssim(&xs, &ys, dynamic_range / scale, k1, k2);
    }
    finite(direct, "ssim")
}
fn kl(mu_q: &[f64], sigma_q: &[f64], mu_p: &[f64], sigma_p: &[f64]) -> Result<f64, OrganelleError> {
    if mu_q.len() != sigma_q.len() || mu_q.len() != mu_p.len() || mu_q.len() != sigma_p.len() {
        return Err(err("mu_q, sigma_q, mu_p, sigma_p must have equal length"));
    }
    if mu_q.is_empty() {
        return Err(err("distributions must not be empty"));
    }
    if sigma_q.iter().chain(sigma_p).any(|&s| s <= 0.0) {
        return Err(err("Standard deviations must be strictly positive."));
    }
    finite(
        sum_ascending(
            (0..mu_q.len())
                .map(|i| {
                    let direct = (sigma_p[i] / sigma_q[i]).ln()
                        + (sigma_q[i].powi(2) + (mu_q[i] - mu_p[i]).powi(2))
                            / (2.0 * sigma_p[i].powi(2))
                        - 0.5;
                    if direct.is_finite() {
                        direct
                    } else {
                        // sigma^2 overflowed/underflowed although KL is finite.
                        let ratio = sigma_q[i] / sigma_p[i];
                        let d = mu_q[i] / sigma_p[i] - mu_p[i] / sigma_p[i];
                        sigma_p[i].ln() - sigma_q[i].ln() + 0.5 * (ratio * ratio + d * d) - 0.5
                    }
                })
                .collect(),
        ),
        "kl",
    )
}
fn free_energy(
    mu_q: &[f64],
    sigma_q: &[f64],
    mu_p: &[f64],
    sigma_p: &[f64],
    obs: &[f64],
    sigma_obs: &[f64],
) -> Result<f64, OrganelleError> {
    if sigma_obs.iter().any(|&s| s <= 0.0) {
        return Err(err("sigma_obs must be strictly positive."));
    }
    if obs.len() != sigma_obs.len() || obs.len() != mu_q.len() {
        return Err(err("obs, sigma_obs, mu_q must have equal length"));
    }
    let recon = 0.5
        * sum_ascending(
            (0..obs.len())
                .map(|i| {
                    let direct = (obs[i] - mu_q[i]).powi(2) / sigma_obs[i].powi(2)
                        + (2.0 * std::f64::consts::PI * sigma_obs[i].powi(2)).ln();
                    if direct.is_finite() {
                        direct
                    } else {
                        // sigma_obs^2 overflowed/underflowed although finite.
                        let r = obs[i] / sigma_obs[i] - mu_q[i] / sigma_obs[i];
                        r * r + (2.0 * std::f64::consts::PI).ln() + 2.0 * sigma_obs[i].ln()
                    }
                })
                .collect(),
        );
    finite(kl(mu_q, sigma_q, mu_p, sigma_p)? + recon, "free_energy")
}
fn belief_update(
    mu_q: &[f64],
    obs: &[f64],
    a: &[Vec<f64>],
    sigma_obs: &[f64],
    eta: f64,
) -> Result<Vec<f64>, OrganelleError> {
    if mu_q.is_empty() || obs.is_empty() {
        return Err(err("mu_q and obs must not be empty"));
    }
    if sigma_obs.len() != obs.len() {
        return Err(err("sigma_obs must match observation dimensionality."));
    }
    if sigma_obs.iter().any(|&s| s <= 0.0) {
        return Err(err("sigma_obs must be strictly positive."));
    }
    if a.len() != obs.len() || a.iter().any(|r| r.len() != mu_q.len()) {
        return Err(err("A shape incompatible with obs and mu_q."));
    }
    // Wave113: scaled_dot for pred; sequential quotient because
    // sigma_obs^2 under/overflowed although the quotient is finite.
    let pred: Vec<f64> = a.iter().map(|row| scaled_dot(row, mu_q)).collect();
    let weighted: Vec<f64> = obs
        .iter()
        .zip(&pred)
        .zip(sigma_obs)
        .map(|((o, p), s)| (o / s - p / s) / s)
        .collect();
    let grad: Vec<f64> = (0..mu_q.len())
        .map(|j| -sum_ascending(a.iter().zip(&weighted).map(|(row, w)| row[j] * w).collect()))
        .collect();
    mu_q.iter()
        .zip(&grad)
        .map(|(m, g)| finite(m - eta * g, "mu_q_new"))
        .collect()
}
fn hybrid(
    packet: &Value,
    route_in: &Value,
) -> Result<(Value, Vec<f64>, Vec<f64>, f64), OrganelleError> {
    if !packet.is_object() {
        return Err(err(format!(
            "packet must be an object, got {}",
            shape(packet)
        )));
    }
    // Wave149: route is echoed back; invisible keys at any depth were
    // passed through as lookalike identities.
    fn check_route_keys(v: &Value) -> Result<(), OrganelleError> {
        match v {
            Value::Object(o) => {
                for (k, val) in o {
                    if k.chars().any(is_invisible) {
                        return Err(err(
                            "route keys must not contain invisible or control characters",
                        ));
                    }
                    check_route_keys(val)?;
                }
                Ok(())
            }
            Value::Array(a) => a.iter().try_for_each(check_route_keys),
            _ => Ok(()),
        }
    }
    check_route_keys(route_in)?;
    let pick = |v: &Value| -> Result<String, OrganelleError> {
        // Validate every present text field, even lower-priority ones.
        for k in ["text_surface", "raw_command", "text"] {
            if let Some(s) = v.get(k) {
                if !s.is_string() {
                    return Err(err(format!("{k} must be a string, got {}", shape(s))));
                }
            }
        }
        for k in ["text_surface", "raw_command", "text"] {
            if let Some(s) = v.get(k) {
                let s = s.as_str().unwrap();
                if !s.is_empty() {
                    if s.chars().count() > 1_000_000 {
                        return Err(err("text exceeds 1000000 chars"));
                    }
                    return Ok(s.to_string());
                }
            }
        }
        Ok(String::new())
    };
    let text_in = pick(packet)?;
    // Passthrough budget on borrowed route (keys + string values,
    // recursive) before cloning/echoing it.
    fn char_budget(v: &Value) -> usize {
        // Wave113: chars only let a 2M-node numeric array through to
        // be cloned and echoed; count every node too.
        match v {
            Value::String(s) => 1 + s.chars().count(),
            Value::Array(a) => 1 + a.iter().map(char_budget).sum::<usize>(),
            Value::Object(o) => {
                1 + o
                    .iter()
                    .map(|(k, val)| k.chars().count() + char_budget(val))
                    .sum::<usize>()
            }
            _ => 1,
        }
    }
    if char_budget(route_in) > 1_000_000 {
        return Err(err("route exceeds 1000000 total chars"));
    }
    let mut route = route_in
        .as_object()
        .ok_or_else(|| err(format!("route must be an object, got {}", shape(route_in))))?
        .clone();
    route.insert(
        "engine_channel".into(),
        serde_json::json!("cpu_fairyfuse_ternary"),
    );
    route.insert("outbound_state".into(), serde_json::json!("draft_only"));
    let route_val = Value::Object(route.clone());
    let text_out = pick(&route_val)?;
    let mut vec_in: Vec<f64> = text_in.chars().map(|c| c as u32 as f64).collect();
    let mut vec_out: Vec<f64> = text_out.chars().map(|c| c as u32 as f64).collect();
    let max_len = vec_in.len().max(vec_out.len());
    vec_in.resize(max_len, 0.0);
    vec_out.resize(max_len, 0.0);
    let similarity = ssim(&vec_in, &vec_out, 255.0, 0.01, 0.03)?;
    let sigma_obs = vec![1e-6 + (1.0 - similarity) * 255.0f64.powi(2); max_len];
    let fe = free_energy(
        &vec_out,
        &vec![1.0; max_len],
        &vec![0.0; max_len],
        &vec![10.0; max_len],
        &vec_in,
        &sigma_obs,
    )?;
    route.insert("similarity".into(), serde_json::json!(similarity));
    route.insert("free_energy".into(), serde_json::json!(fe));
    route.insert("_vec_input".into(), serde_json::json!(vec_in));
    route.insert("_vec_output".into(), serde_json::json!(vec_out));
    Ok((Value::Object(route), vec_in, vec_out, similarity))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "ssim" => check_fields(input, &["x", "y", "dynamic_range", "k1", "k2"])?,
        "kl" => check_fields(input, &["mu_q", "sigma_q", "mu_p", "sigma_p"])?,
        "free_energy" => check_fields(
            input,
            &["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],
        )?,
        "belief_update" => check_fields(input, &["mu_q", "obs", "A", "sigma_obs", "eta"])?,
        "hybrid" => check_fields(input, &["packet", "route"])?,
        "refine" | "evaluate" => check_fields(input, &["packet", "route", "eta"])?,
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    }
    match op {
        "ssim" => {
            // Optionals first: mistyped values masked by malformed x/y.
            let dynamic_range = num_or(input, "dynamic_range", 255.0)?;
            let k1 = num_or(input, "k1", 0.01)?;
            let k2 = num_or(input, "k2", 0.03)?;
            Ok(serde_json::json!({"ssim": ssim(
                &f64_list_named(field(input, "x")?, "x")?, &f64_list_named(field(input, "y")?, "y")?,
                dynamic_range, k1, k2)?}))
        }
        "kl" => Ok(serde_json::json!({"kl": kl(
            &f64_list_named(field(input, "mu_q")?, "mu_q")?, &f64_list_named(field(input, "sigma_q")?, "sigma_q")?,
            &f64_list_named(field(input, "mu_p")?, "mu_p")?, &f64_list_named(field(input, "sigma_p")?, "sigma_p")?)?})),
        "free_energy" => Ok(serde_json::json!({"free_energy": free_energy(
            &f64_list_named(field(input, "mu_q")?, "mu_q")?, &f64_list_named(field(input, "sigma_q")?, "sigma_q")?,
            &f64_list_named(field(input, "mu_p")?, "mu_p")?, &f64_list_named(field(input, "sigma_p")?, "sigma_p")?,
            &f64_list_named(field(input, "obs")?, "obs")?, &f64_list_named(field(input, "sigma_obs")?, "sigma_obs")?)?})),
        "belief_update" => {
            let eta = num_or(input, "eta", 0.1)?;
            Ok(serde_json::json!({"mu_q_new": belief_update(
                &f64_list_named(field(input, "mu_q")?, "mu_q")?, &f64_list_named(field(input, "obs")?, "obs")?,
                &matrix_named(field(input, "A")?, "A")?, &f64_list_named(field(input, "sigma_obs")?, "sigma_obs")?,
                eta)?}))
        }
        "hybrid" => {
            let (route, _, _, _) = hybrid(field(input, "packet")?, field(input, "route")?)?;
            Ok(route)
        }
        "refine" | "evaluate" => {
            let eta = num_or(input, "eta", 0.05)?;
            let (route, vec_in, vec_out, similarity) =
                hybrid(field(input, "packet")?, field(input, "route")?)?;
            let n = vec_in.len();
            let sigma_obs = vec![1e-6 + (1.0 - similarity) * 255.0f64.powi(2); n];
            // Identity-A belief step computed directly (was an n x n
            // identity matrix: quadratic memory for long text).
            let mu_new: Vec<f64> = vec_out
                .iter()
                .zip(&vec_in)
                .zip(&sigma_obs)
                .map(|((m, o), s)| finite(m + eta * (o - m) / s.powi(2), "mu_q_new"))
                .collect::<Result<_, _>>()?;
            let fe_new = free_energy(
                &mu_new,
                &vec![1.0; n],
                &vec![0.0; n],
                &vec![10.0; n],
                &vec_in,
                &sigma_obs,
            )?;
            if op == "evaluate" {
                return Ok(serde_json::json!({"similarity": similarity,
                    "free_energy_initial": route["free_energy"],
                    "free_energy_refined": fe_new}));
            }
            let mut route = route.as_object().unwrap().clone();
            route.insert("refined_output_vector".into(), serde_json::json!(mu_new));
            route.insert("free_energy_refined".into(), serde_json::json!(fe_new));
            route.insert("belief_update_step".into(), serde_json::json!(eta));
            Ok(Value::Object(route))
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
        name: "ssim-vfe".to_string(),
        codon: "sv".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference SSIM-VFE hybrid organelle (ALGOS ssim_vfe.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "ssim".to_string(),
                description: "1-D SSIM; x and y equal length non-empty capped 100000; dynamic_range > 0 exclusive; k1 k2 >= 0; defaults 255 0.01 0.03; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x", "y"],"properties":{"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"y":{"type":"array","maxItems":100000,"items":{"type":"number"}},"dynamic_range":{"type":"number","minimum":0,"default":255},"k1":{"type":"number","minimum":0,"default":0.01},"k2":{"type":"number","minimum":0,"default":0.03}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "kl".to_string(),
                description: "Gaussian KL summed; equal length non-empty capped 100000; sigma strictly positive; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q", "sigma_q", "mu_p", "sigma_p"],"properties":{"mu_q":{"type":"array","maxItems":100000,"items":{"type":"number"}},"sigma_q":{"type":"array","maxItems":100000,"items":{"type":"number"}},"mu_p":{"type":"array","maxItems":100000,"items":{"type":"number"}},"sigma_p":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "free_energy".to_string(),
                description: "Gaussian variational free energy; equal length capped 100000; sigma strictly positive; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],"properties":{"mu_q":{"type":"array","maxItems":100000,"items":{"type":"number"}},"sigma_q":{"type":"array","maxItems":100000,"items":{"type":"number"}},"mu_p":{"type":"array","maxItems":100000,"items":{"type":"number"}},"sigma_p":{"type":"array","maxItems":100000,"items":{"type":"number"}},"obs":{"type":"array","maxItems":100000,"items":{"type":"number"}},"sigma_obs":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "belief_update".to_string(),
                description: "One perception gradient step; eta default 0.1; sigma strictly positive; A capped 100000 elements; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q", "obs", "A", "sigma_obs"],"properties":{"mu_q":{"type":"array","maxItems":100000,"items":{"type":"number"}},"obs":{"type":"array","maxItems":100000,"items":{"type":"number"}},"A":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"sigma_obs":{"type":"array","maxItems":100000,"items":{"type":"number"}},"eta":{"type":"number","default":0.1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hybrid".to_string(),
                description: "Route packet + SSIM + free energy (route supplied); packet and route objects; text capped 1000000 chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet", "route"],"properties":{"packet":{"type":"object"},"route":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "refine".to_string(),
                description: "Hybrid + belief refine (route supplied); packet and route objects; text capped 1000000 chars; eta default 0.05".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet", "route"],"properties":{"packet":{"type":"object"},"route":{"type":"object"},"eta":{"type":"number","default":0.05}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "evaluate".to_string(),
                description: "Similarity + FE + refined FE (route supplied); packet and route objects; text capped 1000000 chars; eta default 0.05".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet", "route"],"properties":{"packet":{"type":"object"},"route":{"type":"object"},"eta":{"type":"number","default":0.05}}}),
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
