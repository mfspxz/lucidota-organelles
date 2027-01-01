//! ref-jepa (codon `je`) — exact port of
//! remote-migrations/diogenes/ALGOS/jepa_energy.py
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
#[allow(dead_code)]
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
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, r)| f64_list_named(r, &format!("{name}[{i}]")))
        .collect()
}
#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    matrix_named(v, "matrix")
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    // Wave112: terms summed in input order lost small terms against a
    // large head term (1e16 + 100x1 - 1e16 = 0); ascending order.
    let mut terms: Vec<f64> = a.iter().zip(b).map(|(u, v)| u * v).collect();
    terms.sort_by(|x, y| {
        x.abs()
            .partial_cmp(&y.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // Wave145: ascending plain sum still lost cancelling terms
    // (1 + 1e16 - 1e16 = 0); Neumaier compensation preserves them.
    let neumaier = |xs: &[f64]| -> f64 {
        let mut sum = 0.0f64;
        let mut comp = 0.0f64;
        for &x in xs {
            let next = sum + x;
            if sum.abs() >= x.abs() {
                comp += (sum - next) + x;
            } else {
                comp += (x - next) + sum;
            }
            sum = next;
        }
        sum + comp
    };
    let direct: f64 = neumaier(&terms);
    if direct.is_finite() {
        return direct;
    }
    // Term overflow (inf + -inf = NaN) losing a finite dot: rescale.
    let ma = a.iter().map(|u| u.abs()).fold(0.0, f64::max);
    let mb = b.iter().map(|v| v.abs()).fold(0.0, f64::max);
    if ma == 0.0 || mb == 0.0 {
        return direct;
    }
    let mut scaled: Vec<f64> = a.iter().zip(b).map(|(u, v)| (u / ma) * (v / mb)).collect();
    scaled.sort_by(|x, y| {
        x.abs()
            .partial_cmp(&y.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let s: f64 = neumaier(&scaled);
    s * ma * mb
}
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter().map(|row| scaled_dot(row, x)).collect()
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
fn finite_vec(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} not finite")));
    }
    Ok(())
}
fn capped_matrix(v: &Value, what: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // Borrowed shape cap before converting any entry: a mistyped entry
    // masked the cap error.
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{what} must be an array, got {}", shape(v))))?;
    let total: usize = rows
        .iter()
        .map(|r| r.as_array().map_or(0, |a| a.len()))
        .sum();
    if rows.len() > 100_000 || total > 100_000 {
        return Err(err(format!("{what} exceeds 100000 elements")));
    }
    matrix_named(v, what)
}

fn normalize(v: Vec<f64>) -> Vec<f64> {
    // Max-scaled norm: 1e308-scale vectors stay finite instead of
    // norm=inf -> inf/inf=NaN serialized as null.
    let mx = v.iter().map(|x| x.abs()).fold(0.0, f64::max);
    if mx == 0.0 {
        return v.into_iter().map(nz).collect();
    }
    let scaled: Vec<f64> = v.iter().map(|x| x / mx).collect();
    let sn = norm(&scaled);
    if mx * sn < 1e-12 {
        return v.into_iter().map(nz).collect();
    }
    scaled.iter().map(|x| nz(x / sn)).collect()
}
fn check_linear(w: &[Vec<f64>], inp_len: usize, what: &str) -> Result<(), OrganelleError> {
    if w.iter().any(|r| r.len() != inp_len) {
        return Err(err(format!("{what} rows must match input length")));
    }
    Ok(())
}
fn encoder(input: &Value, x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    if x.is_empty() {
        return Err(err("encoder input must be non-empty"));
    }
    let w = capped_matrix(field(input, "W_enc")?, "W_enc")?;
    if w.is_empty() {
        return Err(err("W_enc must be non-empty"));
    }
    check_linear(&w, x.len(), "W_enc")?;
    let mut s = matvec(&w, x);
    finite_vec(&s, "encoder pre-activation")?;
    if input.get("b_enc").is_some() {
        let b = f64_list_named(field(input, "b_enc")?, "b_enc")?;
        if b.len() != s.len() {
            return Err(err("b_enc length must match W_enc rows"));
        }
        for i in 0..s.len() {
            s[i] += b[i];
        }
        finite_vec(&s, "encoder pre-activation")?;
    }
    Ok(normalize(s))
}
fn predictor(input: &Value, s_y: &[f64], z: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let w = capped_matrix(field(input, "W_pred")?, "W_pred")?;
    if w.is_empty() {
        return Err(err("W_pred must be non-empty"));
    }
    let inp: Vec<f64> = s_y.iter().chain(z).cloned().collect();
    if inp.is_empty() {
        return Err(err("predictor input must be non-empty"));
    }
    check_linear(&w, inp.len(), "W_pred")?;
    let mut p = matvec(&w, &inp);
    finite_vec(&p, "predictor pre-activation")?;
    if input.get("b_pred").is_some() {
        let b = f64_list_named(field(input, "b_pred")?, "b_pred")?;
        if b.len() != p.len() {
            return Err(err("b_pred length must match W_pred rows"));
        }
        for i in 0..p.len() {
            p[i] += b[i];
        }
        finite_vec(&p, "predictor pre-activation")?;
    }
    Ok(normalize(p))
}
fn energy(input: &Value, x: &[f64], y: &[f64], z: &[f64]) -> Result<f64, OrganelleError> {
    let s_x = encoder(input, x)?;
    let s_y = encoder(input, y)?;
    let p = predictor(input, &s_y, z)?;
    if s_x.len() != p.len() {
        return Err(err("encoder and predictor output lengths must match"));
    }
    let e: f64 = s_x.iter().zip(&p).map(|(a, b)| (a - b) * (a - b)).sum();
    if !e.is_finite() {
        return Err(err("energy not finite"));
    }
    Ok(nz(e))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "encoder" => &["x", "W_enc", "b_enc"],
        "predictor" => &["s_y", "z", "W_pred", "b_pred"],
        "energy" => &["x", "y", "z", "W_enc", "b_enc", "W_pred", "b_pred"],
        "loss_batch" => &["X", "Y", "Z", "W_enc", "b_enc", "W_pred", "b_pred"],
        "collapse_check" => &["X_samples", "W_enc", "b_enc"],
        "vicreg" => &["Z1", "Z2", "lambda_var", "lambda_cov"],
        "init" => &[],
        _ => {
            return Err(OrganelleError::new(
                "not_found",
                format!("unknown op {}", echo(op)),
            ))
        }
    };
    check_fields(input, allowed)?;
    // Optional biases first: mistyped b_enc/b_pred were masked by
    // malformed required fields.
    for key in ["b_enc", "b_pred"] {
        if let Some(v) = input.get(key) {
            f64_list_named(v, key)?;
        }
    }
    match op {
        "encoder" => Ok(serde_json::json!({"s":
            encoder(input, &f64_list_named(field(input, "x")?, "x")?)?})),
        "predictor" => Ok(serde_json::json!({"p": predictor(input,
            &f64_list_named(field(input, "s_y")?, "s_y")?, &f64_list_named(field(input, "z")?, "z")?)?})),
        "energy" => Ok(serde_json::json!({"energy": energy(input,
            &f64_list_named(field(input, "x")?, "x")?, &f64_list_named(field(input, "y")?, "y")?,
            &f64_list_named(field(input, "z")?, "z")?)?})),
        "loss_batch" => {
            let (x, y, z) = (
                capped_matrix(&input["X"], "X")?,
                capped_matrix(&input["Y"], "Y")?,
                capped_matrix(&input["Z"], "Z")?,
            );
            let enc_elems: usize = capped_matrix(field(input, "W_enc")?, "W_enc")?
                .iter()
                .map(|r| r.len())
                .sum();
            let pred_elems: usize = capped_matrix(field(input, "W_pred")?, "W_pred")?
                .iter()
                .map(|r| r.len())
                .sum();
            if x.len().saturating_mul(enc_elems + pred_elems) > 10_000_000 {
                return Err(err("loss_batch work exceeds 10000000"));
            }
            if x.is_empty() || y.len() != x.len() || z.len() != x.len() {
                return Err(err("X/Y/Z must be non-empty and equal length"));
            }
            let mut total = 0.0;
            for i in 0..x.len() {
                total += energy(input, &x[i], &y[i], &z[i])?;
            }
            let loss = total / x.len() as f64;
            if !loss.is_finite() {
                return Err(err("loss not finite"));
            }
            Ok(serde_json::json!({"loss": nz(loss)}))
        }
        "collapse_check" => {
            let samples = capped_matrix(&input["X_samples"], "X_samples")?;
            let enc_elems: usize = capped_matrix(field(input, "W_enc")?, "W_enc")?
                .iter()
                .map(|r| r.len())
                .sum();
            if samples.len().saturating_mul(enc_elems) > 10_000_000 {
                return Err(err("collapse_check work exceeds 10000000"));
            }
            if samples.is_empty() {
                return Err(err("X_samples must be non-empty"));
            }
            let reps: Vec<Vec<f64>> = samples
                .iter()
                .map(|x| encoder(input, x))
                .collect::<Result<_, _>>()?;
            let d = reps.first().map_or(0, |r| r.len());
            if d == 0 {
                return Err(err("encoder output must be non-empty"));
            }
            let mean_var = (0..d)
                .map(|j| {
                    let mean = reps.iter().map(|r| r[j]).sum::<f64>() / reps.len() as f64;
                    reps.iter()
                        .map(|r| (r[j] - mean) * (r[j] - mean))
                        .sum::<f64>()
                        / reps.len() as f64
                })
                .sum::<f64>()
                / d as f64;
            if !mean_var.is_finite() {
                return Err(err("mean_var not finite"));
            }
            Ok(serde_json::json!({"mean_var": nz(mean_var),
                "collapsed": mean_var < 0.01}))
        }
        "vicreg" => {
            // Optionals first: mistyped lambdas masked by malformed Z.
            let lambda_var = num_or(input, "lambda_var", 25.0)?;
            let lambda_cov = num_or(input, "lambda_cov", 1.0)?;
            if !(0.0..=1e6).contains(&lambda_var) || !(0.0..=1e6).contains(&lambda_cov) {
                return Err(err("lambda_var/lambda_cov must be in [0, 1e6]"));
            }
            let z1 = capped_matrix(&input["Z1"], "Z1")?;
            let z2 = capped_matrix(&input["Z2"], "Z2")?;
            let (batch, d) = (z1.len() as f64, z1.first().map_or(0, |r| r.len()));
            if z1.len() < 2
                || d == 0
                || z2.len() != z1.len()
                || z1.iter().chain(&z2).any(|r| r.len() != d)
            {
                return Err(err("Z1/Z2 must share shape, batch >= 2, dim >= 1"));
            }
            if z1.len().saturating_mul(d).saturating_mul(d) > 10_000_000 {
                return Err(err("vicreg work exceeds 10000000"));
            }
            let var_term = |z: &[Vec<f64>]| -> f64 {
                (0..d)
                    .map(|j| {
                        let mean = z.iter().map(|r| r[j]).sum::<f64>() / batch;
                        let var =
                            z.iter().map(|r| (r[j] - mean) * (r[j] - mean)).sum::<f64>() / batch;
                        if var.is_finite() && mean.is_finite() {
                            (1.0 - (var + 0.0001).sqrt()).max(0.0)
                        } else {
                            // Variance/mean overflowed although the hinge
                            // max(0, 1-std) is finite: rescale the column.
                            let mx = z.iter().map(|r| r[j].abs()).fold(0.0, f64::max);
                            if mx == 0.0 {
                                return f64::INFINITY;
                            }
                            let mean_s = z.iter().map(|r| r[j] / mx).sum::<f64>() / batch;
                            let var_s =
                                z.iter().map(|r| (r[j] / mx - mean_s).powi(2)).sum::<f64>() / batch;
                            // Wave112: 0.0001/mx^2 underflowed to 0,
                            // reporting hinge 1 instead of 0.99 for a
                            // constant huge column; hypot keeps epsilon.
                            let std = (mx * var_s.sqrt()).hypot(0.01);
                            (1.0 - std).max(0.0)
                        }
                    })
                    .sum::<f64>()
                    / d as f64
            };
            let cov_term = |z: &[Vec<f64>]| -> f64 {
                // Wave112: column means overflowed for constant huge
                // columns (mean=inf although cov=0); scale each column
                // by its max, multiply the smaller scale back first.
                let mxs: Vec<f64> = (0..d)
                    .map(|j| z.iter().map(|r| r[j].abs()).fold(0.0, f64::max))
                    .collect();
                let scaled: Vec<Vec<f64>> = z
                    .iter()
                    .map(|r| {
                        (0..d)
                            .map(|j| if mxs[j] == 0.0 { 0.0 } else { r[j] / mxs[j] })
                            .collect()
                    })
                    .collect();
                let means: Vec<f64> = (0..d)
                    .map(|j| scaled.iter().map(|r| r[j]).sum::<f64>() / batch)
                    .collect();
                let mut terms: Vec<f64> = Vec::new();
                for i in 0..d {
                    for j in 0..d {
                        if i != j {
                            let cov_s = scaled
                                .iter()
                                .map(|r| (r[i] - means[i]) * (r[j] - means[j]))
                                .sum::<f64>()
                                / (batch - 1.0);
                            let (lo, hi) = if mxs[i] <= mxs[j] {
                                (mxs[i], mxs[j])
                            } else {
                                (mxs[j], mxs[i])
                            };
                            let cov = cov_s * lo * hi;
                            terms.push(cov * cov);
                        }
                    }
                }
                terms.sort_by(|a, b| {
                    a.abs()
                        .partial_cmp(&b.abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                terms.iter().sum::<f64>() / d as f64
            };
            let var_loss = var_term(&z1) + var_term(&z2);
            let cov_loss = cov_term(&z1) + cov_term(&z2);
            // Wave112: a zero lambda still computed its term, and
            // 0 * inf = NaN rejected a finite weighted loss.
            let loss = (if lambda_var == 0.0 {
                0.0
            } else {
                lambda_var * var_loss
            }) + (if lambda_cov == 0.0 {
                0.0
            } else {
                lambda_cov * cov_loss
            });
            if (lambda_var > 0.0 && !var_loss.is_finite())
                || (lambda_cov > 0.0 && !cov_loss.is_finite())
                || !loss.is_finite()
            {
                return Err(err("vicreg loss not finite"));
            }
            let shown = |v: f64| if v.is_finite() { nz(v) } else { 0.0 };
            Ok(serde_json::json!({"loss": nz(loss),
                "var_loss": shown(var_loss), "cov_loss": shown(cov_loss)}))
        }
        "init" => Err(err(
            "numpy default_rng init not ported; supply explicit W_enc/W_pred",
        )),
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "jepa".to_string(),
        codon: "je".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference JEPA energy organelle (ALGOS jepa_energy.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "encoder".to_string(),
                description: "Normalized linear encoder; handler-enforced: W_enc rows match x length, b_enc length matches W_enc rows, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","W_enc"],"properties":{"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"W_enc":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_enc":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "predictor".to_string(),
                description: "Normalized predictor on [s_y; z]; handler-enforced: W_pred rows match s_y+z length, b_pred length matches W_pred rows, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["s_y","z","W_pred"],"properties":{"s_y":{"type":"array","maxItems":100000,"items":{"type":"number"}},"z":{"type":"array","maxItems":100000,"items":{"type":"number"}},"W_pred":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_pred":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "energy".to_string(),
                description: "JEPA energy ||s_x - p_hat||^2; handler-enforced: encoder and predictor output lengths match, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","y","z","W_enc","W_pred"],"properties":{"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"y":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"z":{"type":"array","maxItems":100000,"items":{"type":"number"}},"W_enc":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_enc":{"type":"array","maxItems":100000,"items":{"type":"number"}},"W_pred":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_pred":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "loss_batch".to_string(),
                description: "Mean batch energy; handler-enforced: X/Y/Z equal length non-empty, integers within 2^53, 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["X","Y","Z","W_enc","W_pred"],"properties":{"X":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"Y":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"Z":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"W_enc":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_enc":{"type":"array","maxItems":100000,"items":{"type":"number"}},"W_pred":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_pred":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "collapse_check".to_string(),
                description: "Mean rep variance + collapsed flag; handler-enforced: non-empty X_samples, integers within 2^53, 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["W_enc","X_samples"],"properties":{"X_samples":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"W_enc":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"b_enc":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "vicreg".to_string(),
                description: "VICReg variance+covariance regularizer; handler-enforced: Z1/Z2 share shape batch >= 2, integers within 2^53, 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["Z1","Z2"],"properties":{"Z1":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"Z2":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"lambda_var":{"type":"number","minimum":0,"maximum":1000000,"default":25},"lambda_cov":{"type":"number","minimum":0,"maximum":1000000,"default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "init".to_string(),
                description: "numpy RNG init (rejected); handler-enforced: always rejected".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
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
