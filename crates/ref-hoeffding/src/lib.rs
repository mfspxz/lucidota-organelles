//! ref-hoeffding (codon `ho`) — exact port of ALGOS/hoeffding_tree.py (bound + should_split) and hoeffding_gini_split.py:60-227 (gini coefficient/impurity/gain, hybrid split, StreamingNode evaluate; numpy impurity = plain sum of squares). ReadOnly, Proven.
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

/// Wave145: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave145: name the actual JSON shape; missing vs null vs mistyped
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

type LabelCounts = std::collections::HashMap<i64, usize>;
type FeatureStats = std::collections::HashMap<String, (LabelCounts, LabelCounts)>;

#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| err("string array required"))
        })
        .collect()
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
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}

pub fn hoeffding_bound(r: f64, delta: f64, n: usize) -> Result<f64, OrganelleError> {
    if !r.is_finite() || r <= 0.0 || !(0.0 < delta && delta < 1.0) || n == 0 {
        return Err(err("r > 0, 0 < delta < 1, n > 0 required"));
    }
    // Wave112: ln(1/delta) overflowed for subnormal delta and lost
    // ~40% near delta=1; -ln(delta) via ln_1p near 1 is exact at both.
    let log_term = if delta > 0.5 {
        -(delta - 1.0).ln_1p()
    } else {
        -delta.ln()
    };
    let direct = ((r * r * log_term) / (2.0 * n as f64)).sqrt();
    if direct.is_finite() && direct > 0.0 {
        return finite(direct, "epsilon");
    }
    // r^2 overflowed/underflowed although epsilon itself is finite.
    finite(r * (log_term / (2.0 * n as f64)).sqrt(), "epsilon")
}
#[derive(Debug, Clone, Serialize)]
pub struct SplitDecision {
    pub should_split: bool,
    pub epsilon: f64,
    pub gain_gap: f64,
    pub reason: String,
}
pub fn should_split(
    best_gain: f64,
    second_best_gain: f64,
    r: f64,
    delta: f64,
    n: usize,
    tie_threshold: f64,
) -> Result<SplitDecision, OrganelleError> {
    if !best_gain.is_finite()
        || !second_best_gain.is_finite()
        || !tie_threshold.is_finite()
        || tie_threshold < 0.0
    {
        return Err(err("gains finite and tie_threshold >= 0 required"));
    }
    let eps = hoeffding_bound(r, delta, n)?;
    let gap = finite(best_gain - second_best_gain, "gain_gap")?;
    let split = gap > eps || eps < tie_threshold;
    let reason = if gap > eps {
        "gap_exceeds_bound"
    } else if eps < tie_threshold {
        "tie_threshold"
    } else {
        "wait"
    };
    Ok(SplitDecision {
        should_split: split,
        epsilon: eps,
        gain_gap: gap,
        reason: reason.into(),
    })
}
pub fn gini_coefficient(values: &[f64]) -> Result<f64, OrganelleError> {
    let mut xs: Vec<f64> = values.to_vec();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if xs.iter().any(|x| !x.is_finite() || *x < 0.0) {
        return Err(err("values must be finite and non-negative"));
    }
    let mut total: f64 = xs.iter().sum();
    if !total.is_finite() || !(xs.len() as f64 * total).is_finite() {
        // Total overflowed although the coefficient is scale-invariant.
        let mx = xs.iter().copied().fold(0.0, f64::max);
        if mx > 0.0 {
            for x in &mut xs {
                *x /= mx;
            }
            total = xs.iter().sum();
        }
    }
    if !total.is_finite() {
        return Err(err("gini_coefficient not finite"));
    }
    if xs.is_empty() || total == 0.0 {
        return Ok(0.0);
    }
    let n = xs.len() as f64;
    finite(
        xs.iter()
            .enumerate()
            .map(|(i, x)| (2.0 * (i + 1) as f64 - n - 1.0) * x)
            .sum::<f64>()
            / (n * total),
        "gini_coefficient",
    )
}
fn counts(labels: &[i64]) -> std::collections::HashMap<i64, usize> {
    let mut c = std::collections::HashMap::new();
    for &l in labels {
        *c.entry(l).or_insert(0) += 1;
    }
    c
}
fn impurity_from_counts(c: &std::collections::HashMap<i64, usize>, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    // Wave145: HashMap iteration order made the float sum order
    // nondeterministic; canonical ascending-count order.
    let mut counts: Vec<usize> = c.values().copied().collect();
    counts.sort_unstable();
    1.0 - counts
        .iter()
        .map(|&v| {
            let p = v as f64 / total as f64;
            p * p
        })
        .sum::<f64>()
}
pub fn gini_impurity(labels: &[i64]) -> f64 {
    impurity_from_counts(&counts(labels), labels.len())
}
pub fn gini_gain(parent: &[i64], left: &[i64], right: &[i64]) -> f64 {
    let (pc, lc, rc) = (counts(parent), counts(left), counts(right));
    let (np, nl, nr) = (parent.len(), left.len(), right.len());
    if np == 0 {
        return 0.0;
    }
    impurity_from_counts(&pc, np)
        - ((nl as f64 / np as f64) * impurity_from_counts(&lc, nl)
            + (nr as f64 / np as f64) * impurity_from_counts(&rc, nr))
}
pub fn should_split_hybrid(
    gains: &[f64],
    delta: f64,
    n: usize,
    tie_threshold: f64,
) -> Result<SplitDecision, OrganelleError> {
    if gains.iter().any(|g| !g.is_finite()) || tie_threshold < 0.0 || !tie_threshold.is_finite() {
        return Err(err("gains finite and tie_threshold >= 0 required"));
    }
    if gains.is_empty() {
        // Wave112: epsilon reported 0 although the bound is positive.
        let epsilon = hoeffding_bound(0.5, delta, n)?;
        return Ok(SplitDecision {
            should_split: false,
            epsilon,
            gain_gap: 0.0,
            reason: "no_candidates".into(),
        });
    }
    let mut sorted = gains.to_vec();
    sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let best = sorted[0];
    let second = if sorted.len() > 1 { sorted[1] } else { 0.0 };
    should_split(best, second, 0.5, delta, n, tie_threshold)
}
fn num_field(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
            shape(v)
        ))
    })
}
fn parse_n(input: &Value) -> Result<usize, OrganelleError> {
    // Wave112: n beyond 2^53 silently rounded through f64.
    let v = field(input, "n")?;
    v.as_u64()
        .filter(|n| *n <= 9_007_199_254_740_992)
        .map(|n| n as usize)
        .ok_or_else(|| {
            err(format!(
                "n must be an integer within 2^53, got {}",
                shape(v)
            ))
        })
}
fn labels_named(v: &Value, name: &str) -> Result<Vec<i64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 entries")));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            // Wave145: labels beyond 2^53 silently rounded for consumers.
            x.as_i64()
                .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_992)
                .ok_or_else(|| {
                    err(format!(
                        "{name}[{i}] must be an integer within 2^53, got {}",
                        shape(x)
                    ))
                })
        })
        .collect()
}
#[allow(dead_code)]
fn labels(v: &Value) -> Result<Vec<i64>, OrganelleError> {
    labels_named(v, "labels")
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Per-op fields: delta/tie only where used (were parsed globally).
    match op {
        "bound" => check_fields(input, &["r", "n", "delta"])?,
        "should_split" => check_fields(
            input,
            &[
                "best_gain",
                "second_best_gain",
                "r",
                "n",
                "delta",
                "tie_threshold",
            ],
        )?,
        "gini_coefficient" => check_fields(input, &["values"])?,
        "gini_impurity" => check_fields(input, &["labels"])?,
        "gini_gain" => check_fields(input, &["parent", "left", "right"])?,
        "hybrid" => check_fields(input, &["gains", "n", "delta", "tie_threshold"])?,
        "streaming" => check_fields(input, &["examples", "delta", "tie_threshold"])?,
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    }
    let opt_num = |key: &str, default: f64| -> Result<f64, OrganelleError> {
        match input.get(key) {
            None => Ok(default),
            Some(v) => exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{key} must be a finite number (integers within 2^53), got {}",
                    shape(v)
                ))
            }),
        }
    };
    let delta = opt_num("delta", 1e-7)?;
    // Validate delta range before any bypass (streaming n<2 returned
    // success without ever checking it).
    if matches!(op, "bound" | "should_split" | "hybrid" | "streaming")
        && !(0.0 < delta && delta < 1.0)
    {
        return Err(err("delta must be in (0,1)"));
    }
    let tie = opt_num("tie_threshold", 0.05)?;
    if tie < 0.0 {
        return Err(err("tie_threshold must be >= 0"));
    }
    match op {
        "bound" => {
            let r = num_field(input, "r")?;
            let n = parse_n(input)?;
            Ok(
                serde_json::json!({"epsilon": hoeffding_bound(r, delta, n)?, "r": nz(r), "delta": delta, "n": n}),
            )
        }
        "should_split" => {
            let best = num_field(input, "best_gain")?;
            let second = opt_num("second_best_gain", 0.0)?;
            let r = opt_num("r", 0.5)?;
            let n = parse_n(input)?;
            Ok(serde_json::to_value(should_split(best, second, r, delta, n, tie)?).unwrap())
        }
        "gini_coefficient" => Ok(serde_json::json!({
            "gini_coefficient": gini_coefficient(&f64_list_named(field(input, "values")?, "values")?)?})),
        "gini_impurity" => Ok(serde_json::json!({
            "gini_impurity": nz(gini_impurity(&labels_named(field(input, "labels")?, "labels")?))})),
        "gini_gain" => {
            let (parent, left, right) = (
                labels_named(field(input, "parent")?, "parent")?,
                labels_named(field(input, "left")?, "left")?,
                labels_named(field(input, "right")?, "right")?,
            );
            let mut combined = counts(&left);
            for (k, v) in counts(&right) {
                *combined.entry(k).or_insert(0) += v;
            }
            if left.len() + right.len() != parent.len() || combined != counts(&parent) {
                return Err(err("left and right must partition parent"));
            }
            Ok(serde_json::json!({"gini_gain": nz(gini_gain(&parent, &left, &right))}))
        }
        "hybrid" => {
            let gains = f64_list_named(field(input, "gains")?, "gains")?;
            let n = parse_n(input)?;
            Ok(serde_json::to_value(should_split_hybrid(&gains, delta, n, tie)?).unwrap())
        }
        "streaming" => {
            // StreamingNode port: examples folded in order, then evaluate_splits.
            let examples = field(input, "examples")?.as_array().ok_or_else(|| {
                err(format!(
                    "examples must be an array, got {}",
                    shape(&input["examples"])
                ))
            })?;
            if examples.len() > 100_000 {
                return Err(err("examples exceeds 100000 entries"));
            }
            let mut class_counts: std::collections::HashMap<i64, usize> =
                std::collections::HashMap::new();
            let mut feature_stats: FeatureStats = std::collections::HashMap::new();
            let mut feature_keys: Option<std::collections::BTreeSet<String>> = None;
            let mut total_feature_entries = 0usize;
            for (ei, ex) in examples.iter().enumerate() {
                check_fields(ex, &["label", "features"])?;
                let label_v = ex
                    .get("label")
                    .ok_or_else(|| err(format!("examples[{ei}].label: missing required field")))?;
                let label = label_v
                    .as_i64()
                    .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_992)
                    .ok_or_else(|| {
                        err(format!(
                            "examples[{ei}].label must be an integer within 2^53, got {}",
                            shape(label_v)
                        ))
                    })?;
                *class_counts.entry(label).or_insert(0) += 1;
                let empty = serde_json::Map::new();
                let feats = match ex.get("features") {
                    None => &empty,
                    Some(v) => v.as_object().ok_or_else(|| {
                        err(format!(
                            "examples[{ei}].features must be an object, got {}",
                            shape(v)
                        ))
                    })?,
                };
                total_feature_entries += feats.len();
                if total_feature_entries > 100_000 {
                    return Err(err("feature entries exceed 100000"));
                }
                let keys: std::collections::BTreeSet<String> = feats.keys().cloned().collect();
                match &feature_keys {
                    None => feature_keys = Some(keys),
                    Some(prev) if *prev != keys => {
                        return Err(err("examples must share the same feature set"));
                    }
                    _ => {}
                }
                for (fid, val) in feats {
                    if fid.trim().is_empty() || fid.trim() != fid {
                        return Err(err("feature ids must be non-blank and unpadded"));
                    }
                    // Wave112: lookalike feature identities accepted.
                    if fid.chars().count() > 4096
                        || fid.chars().any(|c| c.is_control() || is_invisible(c))
                    {
                        return Err(err("feature ids exceed 4096 chars or have controls"));
                    }
                    let bit = val.as_i64().filter(|b| *b == 0 || *b == 1).ok_or_else(|| {
                        err(format!(
                            "features.{} must be 0 or 1, got {}",
                            echo(fid),
                            shape(val)
                        ))
                    })?;
                    let entry = feature_stats.entry(fid.clone()).or_default();
                    if bit == 0 {
                        *entry.0.entry(label).or_insert(0) += 1;
                    } else {
                        *entry.1.entry(label).or_insert(0) += 1;
                    }
                }
            }
            let n = examples.len();
            if n < 2 {
                // Wave145: epsilon reported 0 although the bound is
                // positive (same defect wave112 fixed for empty hybrid).
                let epsilon = if n == 1 {
                    hoeffding_bound(0.5, delta, 1)?
                } else {
                    0.0
                };
                return Ok(
                    serde_json::json!({"should_split": false, "epsilon": epsilon,
                    "gain_gap": 0.0, "reason": "insufficient_examples", "n_examples": n}),
                );
            }
            // Gains from counts directly (was: parent/left/right label
            // vectors re-expanded per feature).
            let np = n as f64;
            let parent_impurity = impurity_from_counts(&class_counts, n);
            let mut gains: Vec<(String, f64)> = feature_stats
                .iter()
                .map(|(fid, (l, r))| {
                    let nl: usize = l.values().sum();
                    let nr: usize = r.values().sum();
                    let gain = parent_impurity
                        - ((nl as f64 / np) * impurity_from_counts(l, nl)
                            + (nr as f64 / np) * impurity_from_counts(r, nr));
                    (fid.clone(), nz(gain))
                })
                .collect();
            gains.sort_by(|a, b| a.0.cmp(&b.0));
            let gain_vals: Vec<f64> = gains.iter().map(|g| g.1).collect();
            let decision = should_split_hybrid(&gain_vals, delta, n, tie)?;
            let mut v = serde_json::to_value(&decision).unwrap();
            v["n_examples"] = serde_json::json!(n);
            v["gains"] = serde_json::json!(gains
                .iter()
                .map(|(f, g)| serde_json::json!({"feature": f, "gain": g}))
                .collect::<Vec<_>>());
            Ok(v)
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
        name: "hoeffding".to_string(),
        codon: "ho".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Hoeffding bound / Gini split organelle (ALGOS hoeffding port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "bound".to_string(),
                description: "Hoeffding epsilon for range r, delta, n; handler-enforced: r > 0 exclusive, delta in (0,1) exclusive, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["r","n"],"properties":{"r":{"type":"number","minimum":0},"n":{"type":"integer","minimum":1,"maximum":9007199254740992u64},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-07}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "should_split".to_string(),
                description: "Split decision from best/second gain; r/delta/tie optional; handler-enforced: r > 0 exclusive, delta in (0,1) exclusive, integers within 2^53"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["best_gain","n"],"properties":{"best_gain":{"type":"number"},"second_best_gain":{"type":"number","default":0},"r":{"type":"number","minimum":0,"default":0.5},"n":{"type":"integer","minimum":1,"maximum":9007199254740992u64},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-07},"tie_threshold":{"type":"number","minimum":0,"default":0.05}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "gini_coefficient".to_string(),
                description: "Gini inequality coefficient of non-negative values; handler-enforced: non-negative values, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "gini_impurity".to_string(),
                description: "Gini impurity of label distribution; handler-enforced: labels within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["labels"],"properties":{"labels":{"type":"array","maxItems":100000,"items":{"type":"integer"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "gini_gain".to_string(),
                description: "Gini impurity reduction of a split; handler-enforced: left and right partition parent, labels within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["parent","left","right"],"properties":{"parent":{"type":"array","maxItems":100000,"items":{"type":"integer"}},"left":{"type":"array","maxItems":100000,"items":{"type":"integer"}},"right":{"type":"array","maxItems":100000,"items":{"type":"integer"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hybrid".to_string(),
                description: "Hoeffding-Gini hybrid split over candidate gains (r=0.5); handler-enforced: delta in (0,1) exclusive, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["gains","n"],"properties":{"gains":{"type":"array","maxItems":100000,"items":{"type":"number"}},"n":{"type":"integer","minimum":1,"maximum":9007199254740992u64},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-07},"tie_threshold":{"type":"number","minimum":0,"default":0.05}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "streaming".to_string(),
                description: "StreamingNode: fold examples, evaluate binary-feature splits; handler-enforced: delta in (0,1) exclusive, canonical feature identity, same feature set, labels within 2^53"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["examples"],"properties":{"examples":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["label"],"properties":{"label":{"type":"integer"},"features":{"type":"object","additionalProperties":{"type":"integer","enum":[0,1]}}}}},"delta":{"type":"number","minimum":0,"maximum":1,"default":1e-07},"tie_threshold":{"type":"number","minimum":0,"default":0.05}}}),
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
