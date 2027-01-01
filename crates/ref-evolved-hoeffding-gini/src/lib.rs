//! ref-evolved-hoeffding-gini (codon `eh`) — exact port of
//! remote-migrations/diogenes/ALGOS/evolved/GAUNTLET_SURVIVORS/gen1_hybrid_hoeffding_tree_gini_coefficient_m13_s6.py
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn exact(v: &Value) -> Option<f64> {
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
fn int_field(input: &Value, key: &str) -> Result<i64, OrganelleError> {
    let v = field(input, key)?;
    v.as_i64()
        .ok_or_else(|| err(format!("{key} must be an integer, got {}", shape(v))))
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

fn hoeffding_bound(r: f64, delta: f64, n: i64) -> Result<f64, OrganelleError> {
    if r <= 0.0 || !(delta > 0.0 && delta < 1.0) || n <= 0 {
        return Err(err("r > 0, 0 < delta < 1, n > 0 required"));
    }
    // r*sqrt(-ln(delta)/(2n)): r*r and 1/delta each overflowed
    // although epsilon itself can be finite.
    let eps = r * (-delta.ln() / (2.0 * n as f64)).sqrt();
    if eps.is_finite() {
        Ok(eps)
    } else {
        Err(err("epsilon not finite"))
    }
}
fn should_split(
    best: f64,
    second: f64,
    r: f64,
    delta: f64,
    n: i64,
    tie: f64,
) -> Result<Value, OrganelleError> {
    if !(0.0..=1.0).contains(&best)
        || !(0.0..=1.0).contains(&second)
        || best < second
        || !(0.0..=1.0).contains(&tie)
    {
        return Err(err("gains/tie must be in [0, 1] with best >= second"));
    }
    let eps = hoeffding_bound(r, delta, n)?;
    let gap = best - second;
    let split = gap > eps || eps < tie;
    let reason = if gap > eps {
        "gap_exceeds_bound"
    } else if eps < tie {
        "tie_threshold"
    } else {
        "wait"
    };
    Ok(
        serde_json::json!({"should_split": split, "epsilon": nz(eps),
        "gain_gap": nz(gap), "reason": reason}),
    )
}
fn check_counts(counts: &[f64], require_positive: bool) -> Result<(), OrganelleError> {
    if counts.is_empty() || counts.iter().any(|c| *c < 0.0) {
        return Err(err("counts must be non-empty and non-negative"));
    }
    if require_positive && counts.iter().sum::<f64>() <= 0.0 {
        return Err(err("counts must have positive total"));
    }
    Ok(())
}
fn dd_sum(xs: &[f64]) -> (f64, f64) {
    // Double-double (two-sum) accumulation: keeps the low word that
    // plain f64 summation discards.
    let (mut s, mut e) = (0.0f64, 0.0f64);
    for &x in xs {
        let t = s + x;
        let bp = t - s;
        e += (s - (t - bp)) + (x - bp);
        s = t;
    }
    let hi = s + e;
    (hi, e - (hi - s))
}
fn impurity(counts: &[f64]) -> f64 {
    // Scaled by max count: sum-overflow safe. Wave109: 1-sum(p^2)
    // cancelled to exactly 0 for a dominant class ([1, 1e-16] -> 0
    // instead of ~2e-16); (S^2-Q)/S^2 in double-double keeps it.
    let scale = counts.iter().copied().fold(0.0f64, f64::max);
    if scale == 0.0 {
        return 0.0;
    }
    let scaled: Vec<f64> = counts.iter().map(|c| c / scale).collect();
    let s = dd_sum(&scaled);
    let squares: Vec<f64> = scaled.iter().map(|c| c * c).collect();
    let q = dd_sum(&squares);
    let q_err: f64 = scaled.iter().map(|c| c.mul_add(*c, -(c * c))).sum();
    let s2_hi = s.0 * s.0;
    let s2_err = s.0.mul_add(s.0, -s2_hi) + 2.0 * s.0 * s.1;
    let numerator = (s2_hi - q.0) + (s2_err - q.1 - q_err);
    (numerator / s2_hi).clamp(0.0, 1.0)
}
fn gain(parent: &[f64], left: &[f64], right: &[f64]) -> Result<f64, OrganelleError> {
    check_counts(parent, true)?;
    check_counts(left, false)?;
    check_counts(right, false)?;
    if left.len() != parent.len() || right.len() != parent.len() {
        return Err(err("parent/left/right lengths must match"));
    }
    for i in 0..parent.len() {
        // Wave109: max(parent,1) accepted children 900x a tiny parent.
        let tol = 1e-9 * parent[i].abs();
        if (left[i] + right[i] - parent[i]).abs() > tol {
            return Err(err("left + right must partition parent"));
        }
    }
    // Weights via max-scaled sums: overflow safe for huge counts.
    let scale = parent.iter().copied().fold(0.0f64, f64::max);
    let wsum = |xs: &[f64]| xs.iter().map(|x| x / scale).sum::<f64>();
    let n_parent = wsum(parent);
    let g = impurity(parent)
        - (wsum(left) / n_parent) * impurity(left)
        - (wsum(right) / n_parent) * impurity(right);
    if g.is_finite() {
        // Gain is mathematically >= 0; clamp cancellation dust.
        Ok(nz(if g < 0.0 && g > -1e-12 { 0.0 } else { g }))
    } else {
        Err(err("gain not finite"))
    }
}
fn gains(input: &Value) -> Result<Vec<(String, f64)>, OrganelleError> {
    let parent = f64_list_named(field(input, "parent")?, "parent")?;
    check_counts(&parent, true)?;
    let splits_v = field(input, "splits")?;
    let splits = splits_v
        .as_object()
        .ok_or_else(|| err(format!("splits must be an object, got {}", shape(splits_v))))?;
    if splits.len() > 100_000 || splits.len().saturating_mul(parent.len()) > 10_000_000 {
        return Err(err("splits work exceeds cap"));
    }
    // Wave109: per-attr cap but no total; attrs are cloned into the
    // output map (3000 x 4096 chars passed).
    if splits.keys().map(|k| k.chars().count()).sum::<usize>() > 10_000_000 {
        return Err(err("split attribute total chars exceeds 10000000"));
    }
    // JSON object iteration sorted-key (Python insertion order adaptation).
    let mut out = Vec::new();
    for (attr, pair) in splits {
        if attr.trim().is_empty() || attr.trim() != attr.as_str() {
            return Err(err("split attribute must be non-blank and unpadded"));
        }
        if attr.chars().count() > 4096 || attr.chars().any(is_invisible) {
            return Err(err(
                "split attribute exceeds 4096 chars or contains control characters",
            ));
        }
        let pair = pair.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
            err(format!(
                "splits[{}] must be [left, right] array, got {}",
                echo(attr),
                shape(pair)
            ))
        })?;
        out.push((
            attr.clone(),
            gain(
                &parent,
                &f64_list_named(&pair[0], &format!("splits[{}][0]", echo(attr)))?,
                &f64_list_named(&pair[1], &format!("splits[{}][1]", echo(attr)))?,
            )?,
        ));
    }
    Ok(out)
}
fn n_samples(input: &Value) -> Result<i64, OrganelleError> {
    match input.get("n_samples") {
        None => Ok(1),
        Some(v) => v.as_i64().filter(|n| *n > 0).ok_or_else(|| {
            err(format!(
                "n_samples must be an integer > 0, got {}",
                shape(v)
            ))
        }),
    }
}
fn max_gain(parent: &[f64]) -> Result<f64, OrganelleError> {
    check_counts(parent, true)?;
    if parent.len() < 2 {
        return Err(err("parent must have at least 2 classes"));
    }
    Ok(1.0 - 1.0 / parent.len() as f64)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "bound" => &["r", "delta", "n"],
        "should_split" => &[
            "best_gain",
            "second_best_gain",
            "r",
            "delta",
            "n",
            "tie_threshold",
        ],
        "gini_coefficient" => &["values"],
        "impurity" => &["counts"],
        "gain" => &["parent", "left", "right"],
        "gains" => &["parent", "splits"],
        "hybrid" => &["parent", "splits", "delta", "n_samples", "tie_threshold"],
        "score" => &["parent", "left", "right", "delta", "n_samples"],
        _ => {
            return Err(OrganelleError::new(
                "not_found",
                format!("unknown op {}", echo(op)),
            ))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "bound" => Ok(serde_json::json!({"epsilon": nz(hoeffding_bound(
            num(input, "r")?, num(input, "delta")?,
            int_field(input, "n")?)?)})),
        "should_split" => {
            let tie = num_or(input, "tie_threshold", 0.05)?;
            should_split(
                num(input, "best_gain")?,
                num(input, "second_best_gain")?,
                num(input, "r")?,
                num(input, "delta")?,
                int_field(input, "n")?,
                tie,
            )
        }
        "gini_coefficient" => {
            let mut xs = f64_list_named(field(input, "values")?, "values")?;
            if xs.is_empty() {
                return Err(err("values must be non-empty"));
            }
            if xs.iter().any(|x| *x < 0.0) {
                return Err(err("values must be non-negative"));
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let scale = xs[xs.len() - 1];
            if scale == 0.0 {
                return Ok(serde_json::json!({"gini": 0.0}));
            }
            // Scale-invariant and centred on the median (coefficients
            // sum to zero): Wave109 the uncentred numerator cancelled
            // for near-equal values. Kahan summation throughout.
            let n = xs.len() as f64;
            let mid = xs[xs.len() / 2];
            let kahan = |terms: &dyn Fn(usize, f64) -> f64| -> f64 {
                let (mut sum, mut c) = (0.0f64, 0.0f64);
                for (i, &x) in xs.iter().enumerate() {
                    let y = terms(i, x) - c;
                    let t = sum + y;
                    c = (t - sum) - y;
                    sum = t;
                }
                sum
            };
            let numerator = kahan(&|i, x| (2.0 * (i + 1) as f64 - n - 1.0) * ((x - mid) / scale));
            let sum = kahan(&|_, x| x / scale);
            let g = numerator / (n * sum);
            let g = if g < 0.0 && g > -1e-12 { 0.0 } else { g };
            if !g.is_finite() {
                return Err(err("gini not finite"));
            }
            Ok(serde_json::json!({"gini": nz(g)}))
        }
        "impurity" => {
            let counts = f64_list_named(field(input, "counts")?, "counts")?;
            check_counts(&counts, true)?;
            Ok(serde_json::json!({"impurity": nz(impurity(&counts))}))
        }
        "gain" => Ok(serde_json::json!({"gain": gain(
            &f64_list_named(field(input, "parent")?, "parent")?,
            &f64_list_named(field(input, "left")?, "left")?,
            &f64_list_named(field(input, "right")?, "right")?)?})),
        "gains" => {
            let obj: serde_json::Map<String, Value> = gains(input)?
                .into_iter()
                .map(|(k, v)| (k, serde_json::json!(v)))
                .collect();
            Ok(serde_json::json!({"gains": Value::Object(obj)}))
        }
        "hybrid" => {
            // Validate optionals before the no-candidates early return:
            // mistyped delta/tie/n_samples were silently ignored there.
            let delta = num_or(input, "delta", 1e-7)?;
            let n = n_samples(input)?;
            let tie = num_or(input, "tie_threshold", 0.05)?;
            if !(delta > 0.0 && delta < 1.0) || !(0.0..=1.0).contains(&tie) {
                return Err(err("0 < delta < 1 and tie in [0, 1] required"));
            }
            let parent = f64_list_named(field(input, "parent")?, "parent")?;
            // Wave109: single-class parent returned vacuous
            // no_candidates here although score rejects it.
            if parent.len() < 2 {
                return Err(err("parent must have at least 2 classes"));
            }
            let g = gains(input)?;
            if g.is_empty() {
                // Wave109: epsilon was 0.0, falsely signalling certainty;
                // report the actual Hoeffding bound.
                return Ok(serde_json::json!({"should_split": false,
                    "epsilon": nz(hoeffding_bound(max_gain(&parent)?, delta, n)?),
                    "gain_gap": 0.0,
                    "reason": "no_candidates", "chosen_attr": ""}));
            }
            let mut sorted = g.clone();
            sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let (best_attr, best_gain) = sorted[0].clone();
            let second = if sorted.len() > 1 { sorted[1].1 } else { 0.0 };
            let mut decision = should_split(best_gain, second, max_gain(&parent)?, delta, n, tie)?;
            // Wave149: a wait decision hid the best attribute and
            // gains; disclose them alongside chosen_attr.
            decision["best_attr"] = serde_json::json!(best_attr.clone());
            decision["best_gain"] = serde_json::json!(nz(best_gain));
            decision["second_best_gain"] = serde_json::json!(nz(second));
            decision["chosen_attr"] =
                serde_json::json!(if decision["should_split"].as_bool().unwrap_or(false) {
                    best_attr
                } else {
                    String::new()
                });
            Ok(decision)
        }
        "score" => {
            // Optionals first: mistyped delta/n_samples masked by parent.
            let delta = num_or(input, "delta", 1e-7)?;
            if !(delta > 0.0 && delta < 1.0) {
                return Err(err("delta must satisfy 0 < delta < 1"));
            }
            let n = n_samples(input)?;
            let parent = f64_list_named(field(input, "parent")?, "parent")?;
            Ok(serde_json::json!({
                "gain": gain(&parent, &f64_list_named(field(input, "left")?, "left")?,
                             &f64_list_named(field(input, "right")?, "right")?)?,
                "epsilon": nz(hoeffding_bound(max_gain(&parent)?, delta, n)?)}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "evolved-hoeffding-gini".to_string(), codon: "eh".to_string(),
        version: "1.0.0".to_string(), description: "Reference evolved Hoeffding-Gini organelle (ALGOS evolved gen1 hybrid hoeffding-tree/gini port)".to_string(),
        contracts: vec![Contract { op: "bound".to_string(), description: "Hoeffding bound; r > 0 exclusive; delta in (0, 1) exclusive; n >= 1; integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["r","delta","n"],"properties":{"r":{"type":"number","minimum":0},"delta":{"type":"number","minimum":0,"maximum":1},"n":{"type":"integer","minimum":1}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "should_split".to_string(), description: "Hoeffding split test; gains and tie in [0, 1] best >= second; tie_threshold default 0.05; r > 0 exclusive; delta in (0, 1) exclusive; n >= 1".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["best_gain","second_best_gain","r","delta","n"],"properties":{"best_gain":{"type":"number","minimum":0,"maximum":1},"second_best_gain":{"type":"number","minimum":0,"maximum":1},"r":{"type":"number","minimum":0},"delta":{"type":"number","minimum":0,"maximum":1},"n":{"type":"integer","minimum":1},"tie_threshold":{"type":"number","minimum":0,"maximum":1}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "gini_coefficient".to_string(), description: "Gini inequality coefficient; values non-negative capped 100000; integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "impurity".to_string(), description: "Gini impurity; counts non-negative positive total capped 100000; integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["counts"],"properties":{"counts":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "gain".to_string(), description: "Gini gain of split; counts non-negative positive total; left + right partitions parent; capped 100000".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["parent","left","right"],"properties":{"parent":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"left":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"right":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "gains".to_string(), description: "Per-attribute Gini gains; counts non-negative positive total; left + right partitions parent; splits capped work".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["parent","splits"],"properties":{"parent":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"splits":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"array","maxItems":100000,"items":{"type":"number","minimum":0}}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "hybrid".to_string(), description: "Hybrid split decision; delta default 1e-7; n_samples default 1; tie_threshold default 0.05; parent at least 2 classes for hybrid score".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["parent","splits"],"properties":{"parent":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"splits":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"array","maxItems":100000,"items":{"type":"number","minimum":0}}}},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-7},"n_samples":{"type":"integer","minimum":1,"default":1},"tie_threshold":{"type":"number","minimum":0,"maximum":1,"default":0.05}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "score".to_string(), description: "Gain + epsilon score; delta default 1e-7; n_samples default 1; parent at least 2 classes for hybrid score; left + right partitions parent".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["parent","left","right"],"properties":{"parent":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"left":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"right":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-7},"n_samples":{"type":"integer","minimum":1,"default":1}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
