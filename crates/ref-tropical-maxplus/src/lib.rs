//! ref-tropical-maxplus (codon `tp`) — exact port of
//! remote-migrations/diogenes/ALGOS/tropical_maxplus.py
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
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

fn no_pos_inf(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    // +inf/NaN would serialize as null, indistinguishable from -inf.
    if v.iter().any(|x| *x == f64::INFINITY || x.is_nan()) {
        return Err(err(format!("{what} overflowed")));
    }
    Ok(())
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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
    let raw = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    // Borrowed shape cap before converting any entry.
    if raw.len() > 100_000
        || raw
            .iter()
            .map(|r| r.as_array().map_or(0, |a| a.len()))
            .sum::<usize>()
            > 100_000
    {
        return Err(err("matrix exceeds 100000 elements"));
    }
    raw.iter().map(f64_list).collect()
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
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn f64_list_inf(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err("number/null array required"))?;
    if a.len() > 100_000 {
        return Err(err("number/null array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            if x.is_null() {
                Ok(f64::NEG_INFINITY)
            } else {
                exact(x).ok_or_else(|| err("number/null required"))
            }
        })
        .collect()
}
fn matrix_inf(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let raw = v.as_array().ok_or_else(|| err("matrix required"))?;
    if raw.len() > 100_000
        || raw
            .iter()
            .map(|r| r.as_array().map_or(0, |a| a.len()))
            .sum::<usize>()
            > 100_000
    {
        return Err(err("matrix exceeds 100000 elements"));
    }
    raw.iter().map(f64_list_inf).collect()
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
type Layers = Vec<(Vec<Vec<f64>>, Vec<f64>)>;
fn layers_of(input: &Value) -> Result<Layers, OrganelleError> {
    let layers = input["layers"]
        .as_array()
        .ok_or_else(|| err("layers required"))?;
    if layers.len() > 100_000 {
        return Err(err("layers exceeds 100000 entries"));
    }
    // Borrowed total-work budget before converting any layer.
    let total: usize = layers
        .iter()
        .map(|l| {
            let w: usize = l["W"].as_array().map_or(0, |rows| {
                rows.iter()
                    .map(|r| r.as_array().map_or(0, |a| a.len()))
                    .sum()
            });
            w + l["b"].as_array().map_or(0, |a| a.len())
        })
        .sum();
    if total > 10_000_000 {
        return Err(err("network work exceeds cap"));
    }
    layers
        .iter()
        .map(|l| {
            check_fields(l, &["W", "b"])?;
            Ok((matrix(&l["W"])?, f64_list(&l["b"])?))
        })
        .collect()
}
fn rectangular(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    if let Some(first) = m.first() {
        if m.iter().any(|r| r.len() != first.len()) {
            return Err(err(format!("{what} rows must all have the same length")));
        }
    }
    Ok(())
}
fn network_eval(
    x: &[f64],
    layers: &[(Vec<Vec<f64>>, Vec<f64>)],
) -> Result<Vec<f64>, OrganelleError> {
    let mut h = x.to_vec();
    let mut work: usize = 0;
    for (w, b) in layers {
        work = work.saturating_add(w.iter().map(|r| r.len()).sum::<usize>());
        if work > 10_000_000 {
            return Err(err("network work exceeds cap"));
        }
        rectangular(w, "layer W")?;
        if b.len() != w.len() {
            return Err(err("layer b length must match W rows"));
        }
        if w.iter().any(|r| r.len() != h.len()) {
            return Err(err("layer W rows must match input length"));
        }
        // Wave114: an empty layer produced empty output, making
        // verify_bound's all() vacuously true for any bound.
        if w.is_empty() {
            return Err(err("layer W must be non-empty"));
        }
        h = w
            .iter()
            .zip(b)
            .map(|(row, bi)| {
                let z = row
                    .iter()
                    .zip(&h)
                    .map(|(wij, hj)| wij + hj)
                    .fold(f64::NEG_INFINITY, f64::max)
                    + bi;
                // Halving fallback: max(w+h)+b overflowed although
                // the result is finite after cancellation with b.
                let z = if z.is_finite() {
                    z
                } else {
                    (row.iter()
                        .zip(&h)
                        .map(|(wij, hj)| wij / 2.0 + hj / 2.0)
                        .fold(f64::NEG_INFINITY, f64::max)
                        + bi / 2.0)
                        * 2.0
                };
                z.max(0.0)
            })
            .collect();
    }
    Ok(h)
}
fn linear_regions(w: &[f64], b: &[f64], x_min: f64, x_max: f64) -> Vec<f64> {
    let mut pts = Vec::new();
    for i in 0..w.len() {
        if w[i] != 0.0 {
            let xp = -b[i] / w[i];
            if x_min <= xp && xp <= x_max {
                pts.push(xp);
            }
        }
    }
    for i in 0..w.len() {
        for j in i + 1..w.len() {
            let dw = w[i] - w[j];
            if dw != 0.0 {
                let mut xp = (b[j] - b[i]) / dw;
                if xp.is_nan() || !dw.is_finite() || !(b[j] - b[i]).is_finite() {
                    // dw/db overflowed (xp NaN, inf, or false -0);
                    // halved ratio is finite.
                    xp = (b[j] / 2.0 - b[i] / 2.0) / (w[i] / 2.0 - w[j] / 2.0);
                }
                if x_min <= xp && xp <= x_max {
                    pts.push(xp);
                }
            }
        }
    }
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    pts.into_iter()
        .filter(|p| *p >= x_min && *p <= x_max)
        .map(nz)
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "t_ops" => {
            check_fields(input, &["A", "B", "coeffs", "x"])?;
            let a = matrix_inf(&input["A"])?;
            let b = matrix_inf(&input["B"])?;
            rectangular(&a, "A")?;
            rectangular(&b, "B")?;
            if a.len() != b.len()
                || a.first().map_or(0, |r| r.len()) != b.first().map_or(0, |r| r.len())
            {
                return Err(err("A and B must have the same shape"));
            }
            if a.first().map_or(0, |r| r.len()) != b.len() {
                return Err(err("A columns must match B rows for t_matmul"));
            }
            let coeffs = f64_list_inf(&input["coeffs"])?;
            let xs = f64_list_inf(&input["x"])?;
            if a.is_empty() || a.iter().any(|r| r.is_empty()) || coeffs.is_empty() || xs.is_empty()
            {
                return Err(err("A, coeffs and x must be non-empty"));
            }
            if coeffs.len().saturating_mul(xs.len()) > 10_000_000 {
                return Err(err("t_polyval work exceeds cap"));
            }
            let matmul_work = a
                .len()
                .saturating_mul(a.first().map_or(0, |r| r.len()))
                .saturating_mul(b.first().map_or(0, |r| r.len()));
            if matmul_work > 10_000_000 {
                return Err(err("t_matmul work exceeds cap"));
            }
            let poly: Vec<f64> = xs
                .iter()
                .map(|x| {
                    coeffs
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            // Wave114: 0 * -inf was NaN (constant term
                            // dropped at x=null); i*x overflowed
                            // although c + i*x is finite after
                            // cancellation (halving fallback).
                            if i == 0 {
                                *c
                            } else if *x == f64::NEG_INFINITY {
                                f64::NEG_INFINITY
                            } else {
                                let t = c + i as f64 * x;
                                if t.is_finite() || t == f64::NEG_INFINITY {
                                    t
                                } else {
                                    (c / 2.0 + i as f64 * (x / 2.0)) * 2.0
                                }
                            }
                        })
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect();
            let flat_a: Vec<f64> = a.iter().flatten().cloned().collect();
            let flat_b: Vec<f64> = b.iter().flatten().cloned().collect();
            let t_add: Vec<f64> = flat_a.iter().zip(&flat_b).map(|(x, y)| x.max(*y)).collect();
            let t_mul: Vec<f64> = flat_a.iter().zip(&flat_b).map(|(x, y)| x + y).collect();
            let t_mm = t_matmul(&a, &b);
            no_pos_inf(&t_add, "t_add")?;
            no_pos_inf(&t_mul, "t_mul")?;
            for row in &t_mm {
                no_pos_inf(row, "t_matmul")?;
            }
            no_pos_inf(&poly, "t_polyval")?;
            Ok(serde_json::json!({
                "t_add": json_inf(&t_add),
                "t_mul": json_inf(&t_mul),
                "t_matmul": t_mm.iter().map(|r| json_inf(r))
                    .collect::<Vec<_>>(),
                "t_polyval": json_inf(&poly)}))
        }
        "network_eval" => {
            check_fields(input, &["x", "layers"])?;
            let x = f64_list(&input["x"])?;
            let layers = layers_of(input)?;
            if x.is_empty() || layers.is_empty() {
                return Err(err("x and layers must be non-empty"));
            }
            let out = network_eval(&x, &layers)?;
            if out.is_empty() || out.iter().any(|v| !v.is_finite()) {
                return Err(err("network output must be non-empty and finite"));
            }
            let out: Vec<f64> = out.iter().map(|v| nz(*v)).collect();
            Ok(serde_json::json!({"output": out}))
        }
        "linear_regions" => {
            check_fields(input, &["W", "b", "x_range"])?;
            let range = f64_list(&input["x_range"])?;
            if range.len() != 2 || range[0] > range[1] {
                return Err(err("x_range must be [lo, hi] with lo <= hi"));
            }
            let (w, b) = (f64_list(&input["W"])?, f64_list(&input["b"])?);
            if w.len() != b.len() {
                return Err(err("W and b must have the same length"));
            }
            if w.is_empty() {
                return Err(err("W and b must be non-empty"));
            }
            if w.len().saturating_mul(w.len()) > 10_000_000 {
                return Err(err("linear_regions pairwise work exceeds cap"));
            }
            Ok(serde_json::json!({"breakpoints":
                linear_regions(&w, &b, range[0], range[1])}))
        }
        "verify_bound" => {
            check_fields(input, &["layers", "x_min", "x_max", "y_bound"])?;
            let layers = layers_of(input)?;
            if layers.is_empty() {
                return Err(err("layers must be non-empty"));
            }
            let (x_min, x_max) = (num(input, "x_min")?, num(input, "x_max")?);
            if x_min > x_max {
                return Err(err("x_min must be <= x_max"));
            }
            if layers[0].0.iter().any(|r| r.len() != 1) || layers[0].1.len() != layers[0].0.len() {
                return Err(err("first layer must take scalar input"));
            }
            let y_bound = num(input, "y_bound")?;
            let w0: Vec<f64> = layers[0].0.iter().flatten().cloned().collect();
            if w0.len().saturating_mul(w0.len()) > 10_000_000 {
                return Err(err("linear_regions pairwise work exceeds cap"));
            }
            let mut candidates = vec![x_min, x_max];
            candidates.extend(linear_regions(&w0, &layers[0].1, x_min, x_max));
            candidates.sort_by(|a, b| a.partial_cmp(b).unwrap());
            candidates.dedup();
            let layer_work: usize = layers
                .iter()
                .map(|(w, b)| w.iter().map(|r| r.len()).sum::<usize>() + b.len())
                .sum();
            if candidates.len().saturating_mul(layer_work) > 10_000_000 {
                return Err(err("verify_bound work exceeds cap"));
            }
            let mut ok = true;
            for xc in &candidates {
                if !network_eval(&[*xc], &layers)?.iter().all(|o| *o <= y_bound) {
                    ok = false;
                }
            }
            let candidates: Vec<f64> = candidates.iter().map(|c| nz(*c)).collect();
            Ok(serde_json::json!({"within_bound": ok,
                "candidates": candidates}))
        }
        _ => Err(OrganelleError::not_found("unknown op".to_string())),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "tropical-maxplus".to_string(),
        codon: "tp".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference tropical max-plus organelle (ALGOS tropical_maxplus.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "t_ops".to_string(),
                description: "t_add/t_mul/t_matmul/t_polyval (null=-inf)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["A","B","coeffs","x"],"properties":{"A":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000}},"B":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000}},"coeffs":{"type":"array","maxItems":100000},"x":{"type":"array","maxItems":100000}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "network_eval".to_string(),
                description: "Tropical ReLU network eval".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","layers"],"properties":{"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"layers":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["W","b"],"properties":{"W":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"b":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "linear_regions".to_string(),
                description: "Breakpoints of max of lines".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["W","b","x_range"],"properties":{"W":{"type":"array","maxItems":100000,"items":{"type":"number"}},"b":{"type":"array","maxItems":100000,"items":{"type":"number"}},"x_range":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "verify_bound".to_string(),
                description: "Output bound at candidates".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["layers","x_min","x_max","y_bound"],"properties":{"layers":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["W","b"],"properties":{"W":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"b":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}},"x_min":{"type":"number"},"x_max":{"type":"number"},"y_bound":{"type":"number"}}}),
                mutation_class: None,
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
