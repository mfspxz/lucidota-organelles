//! ref-rbf-surrogate (codon `rb`) — exact port of
//! remote-migrations/diogenes/ALGOS/rbf_surrogate.py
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

fn gaussian(r: f64, eps: f64) -> f64 {
    (-((eps * r) * (eps * r))).exp()
}
fn euclidean(a: &[f64], b: &[f64]) -> Result<f64, OrganelleError> {
    if a.is_empty() || a.len() != b.len() {
        return Err(err("vectors must be non-empty with same dimension"));
    }
    Ok(a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt())
}
fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let n = b.len();
    if n == 0 || a.len() != n || a.iter().any(|r| r.len() != n) {
        return Err(err(
            "solve_linear requires a non-empty square matrix matching b",
        ));
    }
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, rhs)| {
            let mut r = row.clone();
            r.push(*rhs);
            r
        })
        .collect();
    for col in 0..n {
        // Python max(range(col,n), key=abs): first maximum wins.
        let mut pivot = col;
        for r in col + 1..n {
            if m[r][col].abs() > m[pivot][col].abs() {
                pivot = r;
            }
        }
        if m[pivot][col].abs() < 1e-12 {
            return Err(err("singular surrogate system"));
        }
        m.swap(col, pivot);
        let div = m[col][col];
        for v in m[col].iter_mut() {
            *v /= div;
        }
        for row in 0..n {
            if row == col {
                continue;
            }
            let factor = m[row][col];
            for j in 0..m[row].len() {
                let p = m[col][j];
                m[row][j] -= factor * p;
            }
        }
    }
    Ok(m.iter().map(|row| *row.last().unwrap()).collect())
}
type Fit = (Vec<Vec<f64>>, Vec<f64>, f64);
fn fit(input: &Value) -> Result<Fit, OrganelleError> {
    let centers = matrix(&input["points"])?;
    let y = f64_list(&input["values"])?;
    let eps = num_or(input, "epsilon", 1.0)?;
    let ridge = num_or(input, "ridge", 1e-9)?;
    if centers.is_empty()
        || centers.len() != y.len()
        || centers[0].is_empty()
        || centers.iter().any(|r| r.len() != centers[0].len())
    {
        return Err(err(
            "points must be non-empty rectangular and match values length",
        ));
    }
    if eps <= 0.0 {
        return Err(err("epsilon must be positive"));
    }
    if ridge < 0.0 {
        return Err(err("ridge must be non-negative"));
    }
    let mut k = Vec::new();
    for (i, a) in centers.iter().enumerate() {
        let mut row = Vec::new();
        for (j, b) in centers.iter().enumerate() {
            row.push(gaussian(euclidean(a, b)?, eps) + if i == j { ridge } else { 0.0 });
        }
        k.push(row);
    }
    Ok((centers.clone(), solve_linear(&k, &y)?, eps))
}
fn predict(centers: &[Vec<f64>], w: &[f64], eps: f64, x: &[f64]) -> Result<f64, OrganelleError> {
    let mut s = 0.0;
    for (wi, c) in w.iter().zip(centers) {
        s += wi * gaussian(euclidean(x, c)?, eps);
    }
    Ok(s)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gaussian" => {
            let r = num(input, "r")?;
            let eps = num_or(input, "epsilon", 1.0)?;
            if r < 0.0 {
                return Err(err("r must be non-negative"));
            }
            if eps <= 0.0 {
                return Err(err("epsilon must be positive"));
            }
            Ok(serde_json::json!({"value": gaussian(r, eps)}))
        }
        "euclidean" => Ok(serde_json::json!({"distance":
            euclidean(&f64_list(&input["a"])?, &f64_list(&input["b"])?)?})),
        "solve_linear" => Ok(serde_json::json!({"x":
            solve_linear(&matrix(&input["a"])?, &f64_list(&input["b"])?)?})),
        "fit_predict" => {
            let (centers, w, eps) = fit(input)?;
            let queries = matrix(&input["queries"])?;
            if queries.is_empty() {
                return Err(err("queries required"));
            }
            let mut preds = Vec::new();
            for q in queries {
                preds.push(predict(&centers, &w, eps, &q)?);
            }
            Ok(serde_json::json!({"weights": w, "epsilon": eps,
                "predictions": preds}))
        }
        "grid_search" => {
            let (centers, w, eps) = fit(input)?;
            let cands = matrix(&input["candidates"])?;
            if cands.is_empty() {
                return Err(err("candidates required"));
            }
            let minimize = match input.get("minimize") {
                None => true,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err("minimize must be a boolean"))?,
            };
            let mut best: Option<(Vec<f64>, f64)> = None;
            for c in cands {
                let s = predict(&centers, &w, eps, &c)?;
                // Python min/max: first extremum wins ties.
                let better = match &best {
                    None => true,
                    Some((_, bs)) => {
                        if minimize {
                            s < *bs
                        } else {
                            s > *bs
                        }
                    }
                };
                if better {
                    best = Some((c, s));
                }
            }
            let (point, value) = best.unwrap();
            Ok(serde_json::json!({"point": point, "value": value, "weights": w}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "rbf-surrogate".to_string(),
        codon: "rb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference RBF surrogate organelle (ALGOS rbf_surrogate.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "gaussian".to_string(),
                description: "Gaussian kernel".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["r"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "euclidean".to_string(),
                description: "Euclidean distance".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["a", "b"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "solve_linear".to_string(),
                description: "Gauss-Jordan with partial pivot".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["a", "b"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "fit_predict".to_string(),
                description: "Fit surrogate, predict points (composition)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["points", "values", "queries"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "grid_search".to_string(),
                description: "Best candidate by surrogate prediction".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["points", "values", "candidates"]}),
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
