//! ref-kan (codon `ka`) — exact port of
//! remote-migrations/diogenes/ALGOS/kan.py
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
            return Err(err(format!("unknown field {k}")));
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

fn finite_vec(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} not finite")));
    }
    Ok(())
}
fn finite_mat(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    for r in m {
        finite_vec(r, what)?;
    }
    Ok(())
}
fn nz_vec(v: &[f64]) -> Vec<f64> {
    v.iter().map(|x| nz(*x)).collect()
}
fn nz_mat(m: &[Vec<f64>]) -> Vec<Vec<f64>> {
    m.iter().map(|r| nz_vec(r)).collect()
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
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
    let m: Vec<Vec<f64>> = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect::<Result<_, _>>()?;
    if m.len() > 100_000 || m.iter().map(|r| r.len()).sum::<usize>() > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    Ok(m)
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

fn check_grid_k(grid: &[f64], k: usize) -> Result<(), OrganelleError> {
    if k == 0 || k > 16 {
        return Err(err("k must be an integer 1..=16"));
    }
    if grid.len() < 2 || grid.windows(2).any(|w| w[1] <= w[0]) {
        return Err(err("grid must be strictly increasing with >= 2 points"));
    }
    if !(grid[grid.len() - 1] - grid[0]).is_finite() {
        return Err(err("grid span not finite"));
    }
    Ok(())
}
fn parse_k(v: Option<&Value>) -> Result<usize, OrganelleError> {
    match v {
        None => Ok(3),
        Some(v) => v
            .as_i64()
            .filter(|k| (1..=16).contains(k))
            .map(|k| k as usize)
            .ok_or_else(|| err("k must be an integer 1..=16")),
    }
}
fn basis(x: &[f64], grid: &[f64], k: usize) -> Vec<Vec<f64>> {
    let mut t: Vec<f64> = vec![grid[0]; k - 1];
    t.extend_from_slice(grid);
    t.extend(vec![grid[grid.len() - 1]; k - 1]);
    let n_knots = t.len();
    let mut b: Vec<Vec<f64>> = x
        .iter()
        .map(|&xi| {
            let mut row: Vec<f64> = (0..n_knots - 1)
                .map(|i| {
                    if xi >= t[i] && xi < t[i + 1] {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect();
            if xi == t[n_knots - 1] {
                row[n_knots - 2] = 1.0;
            }
            row
        })
        .collect();
    for order in 2..=k {
        b = x
            .iter()
            .zip(&b)
            .map(|(&xi, brow)| {
                (0..n_knots - order)
                    .map(|i| {
                        let denom_l = t[i + order - 1] - t[i];
                        let denom_r = t[i + order] - t[i + 1];
                        let term_l = if denom_l > 0.0 {
                            (xi - t[i]) / denom_l * brow[i]
                        } else {
                            0.0
                        };
                        let term_r = if denom_r > 0.0 {
                            (t[i + order] - xi) / denom_r * brow[i + 1]
                        } else {
                            0.0
                        };
                        term_l + term_r
                    })
                    .collect()
            })
            .collect();
    }
    // right endpoint: recursion drops the order-1 endpoint term, leaving an
    // all-zero row at xi == grid max; restore partition of unity there.
    for (xi, row) in x.iter().zip(b.iter_mut()) {
        if *xi == grid[grid.len() - 1] {
            for v in row.iter_mut() {
                *v = 0.0;
            }
            if let Some(last) = row.last_mut() {
                *last = 1.0;
            }
        }
    }
    b
}
fn layer(
    x: &[Vec<f64>],
    weights: &Value,
    grid: &[f64],
    k: usize,
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // weights: (n_out, n_in, n_basis)
    let w: Vec<Vec<Vec<f64>>> = weights
        .as_array()
        .ok_or_else(|| err("spline_weights 3-D array required"))?
        .iter()
        .map(|o| {
            o.as_array()
                .ok_or_else(|| err("spline_weights 3-D required"))?
                .iter()
                .map(f64_list)
                .collect::<Result<_, _>>()
        })
        .collect::<Result<_, _>>()?;
    check_grid_k(grid, k)?;
    let n_out = w.len();
    let n_in = x.first().map_or(0, |r| r.len());
    if x.is_empty() || n_in == 0 || n_out == 0 {
        return Err(err("x and spline_weights must be non-empty"));
    }
    let w_elems: usize = w.iter().flat_map(|o| o.iter().map(|r| r.len())).sum();
    if w_elems > 100_000 {
        return Err(err("spline_weights exceeds 100000 elements"));
    }
    let n_basis_pre = grid.len() + k - 2;
    let work = (x.len() as u128) * (n_in as u128) * (n_out as u128) * (n_basis_pre as u128);
    if work > 10_000_000 {
        return Err(err("layer work exceeds cap"));
    }
    if x.iter().any(|r| r.len() != n_in) {
        return Err(err("x rows must have equal length"));
    }
    let n_basis = grid.len() + k - 2;
    if w.iter()
        .any(|o| o.len() != n_in || o.iter().any(|r| r.len() != n_basis))
    {
        return Err(err(
            "spline_weights shape must be (n_out, n_in, grid_size+k-2)",
        ));
    }
    let mut out = vec![vec![0.0; n_out]; x.len()];
    for p in 0..n_in {
        let col: Vec<f64> = x.iter().map(|r| r[p]).collect();
        let b = basis(&col, grid, k);
        for (bi, brow) in b.iter().enumerate() {
            for q in 0..n_out {
                out[bi][q] += dot(brow, &w[q][p]);
            }
        }
    }
    Ok(out)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "basis" => &["x", "grid", "k"],
        "layer" => &["x", "spline_weights", "grid", "k"],
        // Top-level k is unused by forward (layers carry their own);
        // it was silently ignored/validated. Now unknown-field.
        "forward" => &["x", "layers"],
        "init_layer" => &["n_in", "n_out", "grid_size", "grid_range", "k"],
        _ => return Err(OrganelleError::new("not_found", format!("unknown op {op}"))),
    };
    check_fields(input, allowed)?;
    let k = parse_k(input.get("k"))?;
    match op {
        "basis" => {
            let grid = f64_list(&input["grid"])?;
            check_grid_k(&grid, k)?;
            let x = f64_list(&input["x"])?;
            if x.is_empty() {
                return Err(err("x must be non-empty"));
            }
            let work = (x.len() as u128) * (grid.len() as u128 + k as u128) * (k as u128);
            if work > 10_000_000 {
                return Err(err("basis work exceeds cap"));
            }
            let b = basis(&x, &grid, k);
            finite_mat(&b, "basis")?;
            Ok(serde_json::json!({"basis": nz_mat(&b)}))
        }
        "layer" => {
            let out = layer(
                &matrix(&input["x"])?,
                &input["spline_weights"],
                &f64_list(&input["grid"])?,
                k,
            )?;
            finite_mat(&out, "output")?;
            Ok(serde_json::json!({"output": nz_mat(&out)}))
        }
        "forward" => {
            let mut h = matrix(&input["x"])?;
            let layers = input["layers"]
                .as_array()
                .ok_or_else(|| err("layers required"))?;
            if layers.is_empty() || layers.len() > 100_000 {
                return Err(err("layers must be non-empty (<= 100000)"));
            }
            for l in layers {
                check_fields(l, &["spline_weights", "grid", "k"])?;
                h = layer(
                    &h,
                    &l["spline_weights"],
                    &f64_list(&l["grid"])?,
                    parse_k(l.get("k"))?,
                )?;
                finite_mat(&h, "output")?;
            }
            Ok(serde_json::json!({"output": nz_mat(&h)}))
        }
        "init_layer" => {
            let dim = |key: &str| -> Result<i64, OrganelleError> {
                input[key]
                    .as_i64()
                    .filter(|n| (1..=4096).contains(n))
                    .ok_or_else(|| err(format!("{key} must be an integer 1..=4096")))
            };
            let n_in = dim("n_in")?;
            let n_out = dim("n_out")?;
            let grid_size = match input.get("grid_size") {
                None => 5,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (2..=4096).contains(n))
                    .ok_or_else(|| err("grid_size must be an integer 2..=4096"))?,
            };
            let range = if input.get("grid_range").is_some() {
                f64_list(&input["grid_range"])?
            } else {
                vec![-1.0, 1.0]
            };
            if range.len() != 2 || range[1] <= range[0] {
                return Err(err("grid_range must be [lo, hi] with lo < hi"));
            }
            if !(range[1] - range[0]).is_finite() {
                return Err(err("grid_range span not finite"));
            }
            // Per-dim caps alone allowed 4096x4096x4097 allocation.
            let elems = (n_out as u128) * (n_in as u128) * ((grid_size as u128) + (k as u128) - 2);
            if elems > 100_000 {
                return Err(err("init_layer weights exceed 100000 elements"));
            }
            let (lo, hi) = (range[0], range[1]);
            let grid: Vec<f64> = (0..grid_size)
                .map(|i| lo + (hi - lo) * i as f64 / (grid_size - 1) as f64)
                .collect();
            let n_basis = (grid_size as usize) + k - 2;
            let weights = vec![vec![vec![0.0; n_basis]; n_in as usize]; n_out as usize];
            finite_vec(&grid, "grid")?;
            Ok(serde_json::json!({"spline_weights": weights,
                "grid": nz_vec(&grid), "k": k}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "kan".to_string(),
        codon: "ka".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference KAN organelle (ALGOS kan.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "basis".to_string(),
                description: "B-spline basis (Cox-de Boor)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "grid"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "layer".to_string(),
                description: "One KAN layer".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "spline_weights", "grid"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "Compose KAN layers".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "layers"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "init_layer".to_string(),
                description: "Zero-weight layer + uniform grid".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["n_in", "n_out"]}),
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
