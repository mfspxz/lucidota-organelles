//! ref-xgboost (codon `xg`) — exact port of
//! remote-migrations/diogenes/ALGOS/xgboost_objective.py
//! (batch6 lane S). ReadOnly, Proven.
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

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    arr.iter()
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

fn sigmoid(x: f64) -> f64 {
    // Stable both tails (Wave108): p(1-p) hessian was 0 at margin=40
    // because p rounded to exactly 1.
    let e = (-x.abs()).exp();
    if x >= 0.0 {
        1.0 / (1.0 + e)
    } else {
        e / (1.0 + e)
    }
}
fn hess(x: f64) -> f64 {
    let e = (-x.abs()).exp();
    e / ((1.0 + e) * (1.0 + e))
}
fn decompose(x: f64) -> (f64, i32) {
    let bits = x.to_bits();
    let field = ((bits >> 52) & 0x7ff) as i32;
    if field == 0 {
        let (m, e) = decompose(x * 18446744073709551616.0);
        return (m, e - 64);
    }
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1023u64 << 52));
    (m, field - 1023)
}
fn compose(mut m: f64, mut e: i32) -> f64 {
    while e > 0 {
        let step = e.min(512);
        m *= 2f64.powi(step);
        e -= step;
        if !m.is_finite() {
            return m;
        }
    }
    while e < 0 {
        let step = (-e).min(512);
        m /= 2f64.powi(step);
        e += step;
        if m == 0.0 {
            return m;
        }
    }
    m
}
fn scale_pow2(x: f64, e: i32) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let (m, ex) = decompose(x);
    compose(m, ex + e)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sigmoid" => {
            check_fields(input, &["margin"])?;
            if field(input, "margin")?.is_array() {
                let margins = f64_list_named(field(input, "margin")?, "margin")?;
                Ok(serde_json::json!({"p": margins
                    .iter().map(|m| sigmoid(*m)).collect::<Vec<_>>()}))
            } else {
                Ok(serde_json::json!({"p": sigmoid(num(input, "margin")?)}))
            }
        }
        "grad_hess" => {
            check_fields(input, &["y_true", "margin"])?;
            let y = f64_list_named(field(input, "y_true")?, "y_true")?;
            let m = f64_list_named(field(input, "margin")?, "margin")?;
            if y.len() != m.len() {
                return Err(err("y_true/margin length mismatch"));
            }
            // Wave14: labels outside [0, 1] are not binary-logistic labels.
            if y.iter().any(|v| !(0.0..=1.0).contains(v)) {
                return Err(err("y_true values must be in [0, 1]"));
            }
            let p: Vec<f64> = m.iter().map(|x| sigmoid(*x)).collect();
            Ok(serde_json::json!({
                "grad": p.iter().zip(&y).map(|(pi, yi)| nz(pi - yi)).collect::<Vec<_>>(),
                "hess": m.iter().map(|x| nz(hess(*x))).collect::<Vec<_>>() }))
        }
        "leaf_weight" => {
            check_fields(input, &["gradient_sum", "hessian_sum", "reg_lambda"])?;
            let lam = num_or(input, "reg_lambda", 1.0)?;
            let g = num(input, "gradient_sum")?;
            let h = num(input, "hessian_sum")?;
            // Wave14: h+lam <= 0 used to emit inf (JSON null) or a
            // sign-flipped weight.
            if h < 0.0 || lam < 0.0 || h + lam <= 0.0 {
                return Err(err(
                    "hessian_sum and reg_lambda must be >= 0 with positive sum",
                ));
            }
            // scaled: h+lam can overflow although -g/(h+lam) is finite
            let scale = h.max(lam);
            let weight = -(g / scale) / (h / scale + lam / scale);
            if !weight.is_finite() {
                return Err(err("leaf weight not finite"));
            }
            Ok(serde_json::json!({"weight": nz(weight)}))
        }
        "split_gain" => {
            check_fields(
                input,
                &[
                    "left_gradient",
                    "left_hessian",
                    "right_gradient",
                    "right_hessian",
                    "reg_lambda",
                    "gamma",
                ],
            )?;
            let lam = num_or(input, "reg_lambda", 1.0)?;
            let gamma = num_or(input, "gamma", 0.0)?;
            let (gl, hl) = (num(input, "left_gradient")?, num(input, "left_hessian")?);
            let (gr, hr) = (num(input, "right_gradient")?, num(input, "right_hessian")?);
            // Wave14: negative hessians/lambda/gamma and zero denominators
            // used to emit inf/NaN (JSON null) or nonsense gains.
            if hl < 0.0
                || hr < 0.0
                || lam < 0.0
                || gamma < 0.0
                || hl + lam <= 0.0
                || hr + lam <= 0.0
            {
                return Err(err(
                    "hessians, reg_lambda, gamma must be >= 0 with positive denominators",
                ));
            }
            // Terms in log space (Wave108: scaling by gradient alone left
            // hl+lam overflowing to inf for hessians ~1e308, zeroing a
            // finite tiny gain; scaled squares underflowed the same way).
            fn log_sum_pos(terms: &[f64]) -> f64 {
                let top = terms.iter().cloned().fold(0.0f64, f64::max);
                if top == 0.0 {
                    return f64::NEG_INFINITY;
                }
                top.ln() + terms.iter().map(|t| t / top).sum::<f64>().ln()
            }
            let mut terms: Vec<(f64, f64)> = Vec::new();
            if gl != 0.0 {
                terms.push((0.5, 2.0 * gl.abs().ln() - log_sum_pos(&[hl, lam])));
            }
            if gr != 0.0 {
                terms.push((0.5, 2.0 * gr.abs().ln() - log_sum_pos(&[hr, lam])));
            }
            let gsum = 2.0 * (0.5 * gl + 0.5 * gr);
            if gsum != 0.0 {
                terms.push((-0.5, 2.0 * gsum.abs().ln() - log_sum_pos(&[hl, hr, lam])));
            }
            // Direct exponent-scaled arithmetic when scaled squares do
            // not underflow (exact cancellation preserved); log terms
            // only for the underflow regime, where log cancellation
            // error is acceptable relative to the tiny gain.
            let m = gl.abs().max(gr.abs()).max(hl).max(hr).max(lam);
            let direct = if m == 0.0 {
                Some(-gamma)
            } else {
                let e = decompose(m).1;
                let (sgl, sgr, shl, shr, slam) = (
                    scale_pow2(gl, -e),
                    scale_pow2(gr, -e),
                    scale_pow2(hl, -e),
                    scale_pow2(hr, -e),
                    scale_pow2(lam, -e),
                );
                let sgsum = sgl + sgr;
                let underflow = [sgl, sgr, sgsum]
                    .iter()
                    .any(|v| *v != 0.0 && v.abs() < 1e-150);
                if underflow {
                    None
                } else {
                    let parent = sgsum * sgsum / (shl + shr + slam);
                    let children = sgl * sgl / (shl + slam) + sgr * sgr / (shr + slam);
                    Some(scale_pow2(0.5 * (children - parent), e) - gamma)
                }
            };
            let gain = match direct {
                Some(g) => g,
                None if terms.is_empty() => -gamma,
                None => {
                    let top = terms.iter().map(|t| t.1).fold(f64::NEG_INFINITY, f64::max);
                    let s: f64 = terms.iter().map(|&(c, l)| c * (l - top).exp()).sum();
                    s * top.exp() - gamma
                }
            };
            if !gain.is_finite() {
                return Err(err("split gain not finite"));
            }
            Ok(serde_json::json!({"gain": nz(gain)}))
        }
        "config_kwargs" => {
            check_fields(input, &["num_class", "config"])?;
            // optional config shape validated before required num_class
            if let Some(cfg) = input.get("config") {
                if !cfg.is_object() {
                    return Err(err(format!("config must be an object, got {}", shape(cfg))));
                }
            }
            let num_class_v = field(input, "num_class")?;
            let num_class = num_class_v.as_i64().ok_or_else(|| {
                err(format!(
                    "num_class must be an integer, got {}",
                    shape(num_class_v)
                ))
            })?;
            // Wave14: num_class 0/1/negative silently became binary, a
            // non-object config and malformed fields silently defaulted,
            // and an explicit non-binary objective was silently overridden.
            if !(2..=100_000).contains(&num_class) {
                return Err(err("num_class must be >= 2"));
            }
            let cfg = match input.get("config") {
                None => &Value::Null,
                Some(v) if v.is_object() => v,
                Some(v) => return Err(err(format!("config must be an object, got {}", shape(v)))),
            };
            if cfg.is_object() {
                check_fields(
                    cfg,
                    &[
                        "objective",
                        "n_estimators",
                        "learning_rate",
                        "max_depth",
                        "subsample",
                        "colsample_bytree",
                        "reg_lambda",
                        "min_child_weight",
                        "random_state",
                        "n_jobs",
                        "eval_metric",
                        "tree_method",
                    ],
                )?;
            }
            let get_i = |k: &str, d: i64| -> Result<i64, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d),
                    Some(v) => v.as_i64().ok_or_else(|| {
                        err(format!("config.{k} must be an integer, got {}", shape(v)))
                    }),
                }
            };
            let get_f = |k: &str, d: f64| -> Result<f64, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d),
                    Some(v) => exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                            "config.{k} must be a finite number (integers within 2^53), got {}",
                            shape(v)
                        ))
                    }),
                }
            };
            let get_s = |k: &str, d: &str| -> Result<String, OrganelleError> {
                match cfg.get(k) {
                    None => Ok(d.to_string()),
                    Some(v) => v
                        .as_str()
                        .filter(|s| {
                            !s.is_empty()
                                && s.trim() == *s
                                && s.chars().count() <= 4096
                                && !s.chars().any(is_invisible)
                        })
                        .map(String::from)
                        .ok_or_else(|| {
                            err(format!(
                                "config.{k} must be a non-empty unpadded string <=4096 chars, no invisible/control characters, got {}",
                                shape(v)
                            ))
                        }),
                }
            };
            let objective = if num_class > 2 {
                // Wave108: any string was accepted/echoed as objective.
                let o = get_s("objective", "multi:softprob")?;
                if o != "multi:softprob" && o != "multi:softmax" {
                    return Err(err(
                        "multiclass objective must be multi:softprob or multi:softmax",
                    ));
                }
                o
            } else {
                let o = get_s("objective", "binary:logistic")?;
                if o != "binary:logistic" {
                    return Err(err("binary objective must be binary:logistic"));
                }
                o
            };
            let n_estimators = get_i("n_estimators", 96)?;
            let learning_rate = get_f("learning_rate", 0.08)?;
            let max_depth = get_i("max_depth", 5)?;
            let subsample = get_f("subsample", 0.85)?;
            let colsample = get_f("colsample_bytree", 0.85)?;
            let reg_lambda = get_f("reg_lambda", 1.0)?;
            let min_child = get_f("min_child_weight", 1.0)?;
            let random_state = get_i("random_state", 414)?;
            let n_jobs = get_i("n_jobs", -1)?;
            if n_estimators <= 0
                || n_estimators > 1_000_000
                || learning_rate <= 0.0
                || learning_rate > 1.0
                || !(0..=1000).contains(&max_depth)
                || random_state > i32::MAX as i64
                || n_jobs > 100_000
                || !(0.0 < subsample && subsample <= 1.0)
                || !(0.0 < colsample && colsample <= 1.0)
                || reg_lambda < 0.0
                || min_child < 0.0
                || random_state < 0
                || n_jobs == 0
                || n_jobs < -1
            {
                return Err(err("config values out of range"));
            }
            // Wave149: objective was allowlisted (wave108) but
            // tree_method was any clean string echoed into kwargs.
            let tree_method = get_s("tree_method", "hist")?;
            if !matches!(tree_method.as_str(), "auto" | "exact" | "approx" | "hist") {
                return Err(err(format!(
                    "tree_method must be one of auto exact approx hist, got {}",
                    echo(&tree_method)
                )));
            }
            let mut out = serde_json::json!({
                "objective": objective,
                "n_estimators": n_estimators,
                "learning_rate": nz(learning_rate),
                "max_depth": max_depth,
                "subsample": nz(subsample),
                "colsample_bytree": nz(colsample),
                "reg_lambda": nz(reg_lambda),
                "min_child_weight": nz(min_child),
                "random_state": random_state,
                "n_jobs": n_jobs,
                "eval_metric": get_s("eval_metric", "mlogloss")?,
                "tree_method": tree_method });
            if num_class > 2 {
                out["num_class"] = serde_json::json!(num_class);
            }
            Ok(serde_json::json!({"kwargs": out}))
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
        name: "xgboost".to_string(),
        codon: "xg".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference XGBoost objective organelle (ALGOS xgboost_objective.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "sigmoid".to_string(),
                description: "Sigmoid of margin(s); margin number or array capped 100000; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["margin"],"properties":{"margin":{}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "grad_hess".to_string(),
                description: "Binary logistic gradient/hessian; y_true in [0, 1] equal length capped 100000; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["y_true","margin"],"properties":{"y_true":{"type":"array","maxItems":100000,"items":{"type":"number","minimum":0,"maximum":1}},"margin":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "leaf_weight".to_string(),
                description: "Optimal leaf weight; hessian_sum reg_lambda >= 0 positive sum; reg_lambda default 1; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["gradient_sum","hessian_sum"],"properties":{"gradient_sum":{"type":"number"},"hessian_sum":{"type":"number","minimum":0},"reg_lambda":{"type":"number","minimum":0,"default":1.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "split_gain".to_string(),
                description: "Split gain; hessians reg_lambda gamma >= 0; gamma default 0; denominators positive; reg_lambda default 1".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["left_gradient","left_hessian","right_gradient","right_hessian"],"properties":{"left_gradient":{"type":"number"},"left_hessian":{"type":"number","minimum":0},"right_gradient":{"type":"number"},"right_hessian":{"type":"number","minimum":0},"reg_lambda":{"type":"number","minimum":0,"default":1.0},"gamma":{"type":"number","minimum":0,"default":0.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "config_kwargs".to_string(),
                description: "XGBClassifier kwargs from config (composition); num_class in [2, 100000]; learning_rate in (0, 1] exclusive lower; tree_method one of auto exact approx hist; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["num_class"],"properties":{"num_class":{"type":"integer","minimum":2,"maximum":100000},"config":{"type":"object","additionalProperties":false,"properties":{"objective":{"type":"string","minLength":1,"maxLength":4096},"n_estimators":{"type":"integer","minimum":1,"maximum":1000000,"default":96},"learning_rate":{"type":"number","minimum":0,"maximum":1,"default":0.08},"max_depth":{"type":"integer","minimum":0,"maximum":1000,"default":5},"subsample":{"type":"number","minimum":0,"maximum":1,"default":0.85},"colsample_bytree":{"type":"number","minimum":0,"maximum":1,"default":0.85},"reg_lambda":{"type":"number","minimum":0,"default":1.0},"min_child_weight":{"type":"number","minimum":0,"default":1.0},"random_state":{"type":"integer","minimum":0,"default":414},"n_jobs":{"type":"integer","minimum":-1,"maximum":100000,"default":-1},"eval_metric":{"type":"string","minLength":1,"maxLength":4096,"default":"mlogloss"},"tree_method":{"type":"string","minLength":1,"maxLength":4096,"default":"hist"}}}}}),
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
