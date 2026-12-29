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
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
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
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn f64_list_inf(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number/null array required"))?
        .iter()
        .map(|x| {
            if x.is_null() {
                Ok(f64::NEG_INFINITY)
            } else {
                x.as_f64().ok_or_else(|| err("number/null required"))
            }
        })
        .collect()
}
fn matrix_inf(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix required"))?
        .iter()
        .map(f64_list_inf)
        .collect()
}
fn json_inf(v: &[f64]) -> Value {
    serde_json::json!(v
        .iter()
        .map(|x| if x.is_finite() {
            serde_json::json!(x)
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
    input["layers"]
        .as_array()
        .ok_or_else(|| err("layers required"))?
        .iter()
        .map(|l| Ok((matrix(&l["W"])?, f64_list(&l["b"])?)))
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
    for (w, b) in layers {
        rectangular(w, "layer W")?;
        if b.len() != w.len() {
            return Err(err("layer b length must match W rows"));
        }
        if w.iter().any(|r| r.len() != h.len()) {
            return Err(err("layer W rows must match input length"));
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
                let xp = (b[j] - b[i]) / dw;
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
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "t_ops" => {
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
            let poly: Vec<f64> = xs
                .iter()
                .map(|x| {
                    coeffs
                        .iter()
                        .enumerate()
                        .map(|(i, c)| c + i as f64 * x)
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect();
            let flat_a: Vec<f64> = a.iter().flatten().cloned().collect();
            let flat_b: Vec<f64> = b.iter().flatten().cloned().collect();
            Ok(serde_json::json!({
                "t_add": json_inf(&flat_a.iter().zip(&flat_b)
                    .map(|(x, y)| x.max(*y)).collect::<Vec<_>>()),
                "t_mul": json_inf(&flat_a.iter().zip(&flat_b)
                    .map(|(x, y)| x + y).collect::<Vec<_>>()),
                "t_matmul": t_matmul(&a, &b).iter().map(|r| json_inf(r))
                    .collect::<Vec<_>>(),
                "t_polyval": json_inf(&poly)}))
        }
        "network_eval" => Ok(serde_json::json!({"output":
            network_eval(&f64_list(&input["x"])?, &layers_of(input)?)?})),
        "linear_regions" => {
            let range = f64_list(&input["x_range"])?;
            if range.len() != 2 || range[0] > range[1] {
                return Err(err("x_range must be [lo, hi] with lo <= hi"));
            }
            let (w, b) = (f64_list(&input["W"])?, f64_list(&input["b"])?);
            if w.len() != b.len() {
                return Err(err("W and b must have the same length"));
            }
            Ok(serde_json::json!({"breakpoints":
                linear_regions(&w, &b, range[0], range[1])}))
        }
        "verify_bound" => {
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
            let mut candidates = vec![x_min, x_max];
            candidates.extend(linear_regions(&w0, &layers[0].1, x_min, x_max));
            candidates.sort_by(|a, b| a.partial_cmp(b).unwrap());
            candidates.dedup();
            let mut ok = true;
            for xc in &candidates {
                if !network_eval(&[*xc], &layers)?.iter().all(|o| *o <= y_bound) {
                    ok = false;
                }
            }
            Ok(serde_json::json!({"within_bound": ok,
                "candidates": candidates}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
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
                input_schema: serde_json::json!({"type":"object","required":["A", "B"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "network_eval".to_string(),
                description: "Tropical ReLU network eval".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "layers"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "linear_regions".to_string(),
                description: "Breakpoints of max of lines".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["W", "b", "x_range"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "verify_bound".to_string(),
                description: "Output bound at candidates".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["layers", "x_min", "x_max", "y_bound"]}),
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
