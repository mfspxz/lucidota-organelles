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

/// Wave146: extended invisible set (variation selectors incl.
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
/// Wave146: name the actual JSON shape; missing vs null vs mistyped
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
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    matrix_named(v, "matrix")
}
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // Wave112: borrowed shape cap before converting any entry; a
    // mistyped entry in an oversized matrix masked the cap error.
    let rows = v.as_array().ok_or_else(|| {
        err(format!(
            "{name} must be a matrix (array of number arrays), got {}",
            shape(v)
        ))
    })?;
    let total: usize = rows
        .iter()
        .map(|r| r.as_array().map_or(0, |a| a.len()))
        .sum();
    if rows.len() > 100_000 || total > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    rows.iter()
        .enumerate()
        .map(|(i, r)| f64_list_named(r, &format!("{name}[{i}]")))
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
fn neumaier(mut terms: Vec<f64>) -> f64 {
    // Wave146: ascending plain sum lost [1, 1e16, -1e16] -> 0.
    terms.sort_by(|a, b| {
        a.abs()
            .partial_cmp(&b.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for t in terms {
        let next = sum + t;
        if sum.abs() >= t.abs() {
            comp += (sum - next) + t;
        } else {
            comp += (t - next) + sum;
        }
        sum = next;
    }
    sum + comp
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    neumaier(a.iter().zip(b).map(|(x, y)| x * y).collect())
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
    Ok(())
}
fn parse_k(v: Option<&Value>) -> Result<usize, OrganelleError> {
    match v {
        None => Ok(3),
        Some(v) => v
            .as_i64()
            .filter(|k| (1..=16).contains(k))
            .map(|k| k as usize)
            .ok_or_else(|| err(format!("k must be an integer 1..=16, got {}", shape(v)))),
    }
}
fn basis(x: &[f64], grid: &[f64], k: usize) -> Vec<Vec<f64>> {
    if !(grid[grid.len() - 1] - grid[0]).is_finite() {
        // Span overflowed although basis ratios are finite: halving
        // x and grid preserves every Cox-de Boor ratio.
        let xs: Vec<f64> = x.iter().map(|v| v * 0.5).collect();
        let gs: Vec<f64> = grid.iter().map(|v| v * 0.5).collect();
        return basis(&xs, &gs, k);
    }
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
    // Borrowed shape cap before converting any entry: a mistyped entry
    // masked the cap error.
    if let Some(outer) = weights.as_array() {
        let total: usize = outer
            .iter()
            .filter_map(|o| o.as_array())
            .flat_map(|o| o.iter())
            .map(|r| r.as_array().map_or(0, |a| a.len()))
            .sum();
        if total > 100_000 {
            return Err(err("spline_weights exceeds 100000 elements"));
        }
    }
    // Wave112: grid validated before weights conversion (masked grid
    // errors); borrowed weights cap above still runs first.
    check_grid_k(grid, k)?;
    // weights: (n_out, n_in, n_basis)
    let w: Vec<Vec<Vec<f64>>> = weights
        .as_array()
        .ok_or_else(|| {
            err(format!(
                "spline_weights must be a 3-D array, got {}",
                shape(weights)
            ))
        })?
        .iter()
        .enumerate()
        .map(|(oi, o)| {
            o.as_array()
                .ok_or_else(|| {
                    err(format!(
                        "spline_weights[{oi}] must be an array, got {}",
                        shape(o)
                    ))
                })?
                .iter()
                .enumerate()
                .map(|(ii, r)| f64_list_named(r, &format!("spline_weights[{oi}][{ii}]")))
                .collect::<Result<_, _>>()
        })
        .collect::<Result<_, _>>()?;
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
    // Wave112: contributions summed in input order lost small terms
    // against a large head term; collect and sum ascending.
    let mut contrib: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); n_out]; x.len()];
    for p in 0..n_in {
        let col: Vec<f64> = x.iter().map(|r| r[p]).collect();
        let b = basis(&col, grid, k);
        for (bi, brow) in b.iter().enumerate() {
            for q in 0..n_out {
                contrib[bi][q].push(dot(brow, &w[q][p]));
            }
        }
    }
    Ok(contrib
        .into_iter()
        .map(|row| row.into_iter().map(neumaier).collect())
        .collect())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "basis" => &["x", "grid", "k"],
        "layer" => &["x", "spline_weights", "grid", "k"],
        // Top-level k is unused by forward (layers carry their own);
        // it was silently ignored/validated. Now unknown-field.
        "forward" => &["x", "layers"],
        "init_layer" => &["n_in", "n_out", "grid_size", "grid_range", "k"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    let k = parse_k(input.get("k"))?;
    match op {
        "basis" => {
            let grid = f64_list_named(field(input, "grid")?, "grid")?;
            check_grid_k(&grid, k)?;
            let x = f64_list_named(field(input, "x")?, "x")?;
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
                &matrix_named(field(input, "x")?, "x")?,
                field(input, "spline_weights")?,
                &f64_list_named(field(input, "grid")?, "grid")?,
                k,
            )?;
            finite_mat(&out, "output")?;
            Ok(serde_json::json!({"output": nz_mat(&out)}))
        }
        "forward" => {
            let mut h = matrix_named(field(input, "x")?, "x")?;
            let layers_v = field(input, "layers")?;
            let layers = layers_v
                .as_array()
                .ok_or_else(|| err(format!("layers must be an array, got {}", shape(layers_v))))?;
            // Wave112: 100000 layers had no total work bound.
            if layers.is_empty() || layers.len() > 1024 {
                return Err(err("layers must be non-empty (<= 1024)"));
            }
            for (li, l) in layers.iter().enumerate() {
                if !l.is_object() {
                    return Err(err(format!(
                        "layers[{li}] must be an object, got {}",
                        shape(l)
                    )));
                }
                check_fields(l, &["spline_weights", "grid", "k"])?;
                // Optional k first: mistyped k masked by malformed grid.
                let lk = parse_k(l.get("k"))?;
                h = layer(
                    &h,
                    field(l, "spline_weights")?,
                    &f64_list_named(field(l, "grid")?, "grid")?,
                    lk,
                )?;
                finite_mat(&h, "output")?;
            }
            Ok(serde_json::json!({"output": nz_mat(&h)}))
        }
        "init_layer" => {
            let dim = |key: &str| -> Result<i64, OrganelleError> {
                let v = field(input, key)?;
                v.as_i64()
                    .filter(|n| (1..=4096).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "{key} must be an integer 1..=4096, got {}",
                            shape(v)
                        ))
                    })
            };
            // Optionals first: mistyped grid_size/grid_range were
            // masked by malformed n_in/n_out.
            let grid_size = match input.get("grid_size") {
                None => 5,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (2..=4096).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "grid_size must be an integer 2..=4096, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let range = if input.get("grid_range").is_some() {
                f64_list_named(&input["grid_range"], "grid_range")?
            } else {
                vec![-1.0, 1.0]
            };
            if range.len() != 2 || range[1] <= range[0] {
                return Err(err("grid_range must be [lo, hi] with lo < hi"));
            }
            let n_in = dim("n_in")?;
            let n_out = dim("n_out")?;
            // Per-dim caps alone allowed 4096x4096x4097 allocation.
            let elems = (n_out as u128) * (n_in as u128) * ((grid_size as u128) + (k as u128) - 2);
            if elems > 100_000 {
                return Err(err("init_layer weights exceed 100000 elements"));
            }
            let (lo, hi) = (range[0], range[1]);
            let grid: Vec<f64> = (0..grid_size)
                .map(|i| {
                    let frac = i as f64 / (grid_size - 1) as f64;
                    let direct = lo + (hi - lo) * frac;
                    if direct.is_finite() {
                        direct
                    } else {
                        // Span overflowed although the point is finite.
                        lo * (1.0 - frac) + hi * frac
                    }
                })
                .collect();
            // Wave112: generated points can collapse to duplicates at
            // ulp spacing; init emitted a grid basis would reject.
            if grid.windows(2).any(|w| w[1] <= w[0]) {
                return Err(err(
                    "generated grid must be strictly increasing; widen grid_range or reduce grid_size",
                ));
            }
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
                description: "B-spline basis (Cox-de Boor); grid strictly increasing; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","grid"],"properties":{"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"grid":{"type":"array","maxItems":100000,"minItems":2,"items":{"type":"number"}},"k":{"type":"integer","minimum":1,"maximum":16,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "layer".to_string(),
                description: "One KAN layer; grid strictly increasing; spline_weights shape (n_out,n_in,grid_size+k-2); integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","spline_weights","grid"],"properties":{"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"spline_weights":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}},"grid":{"type":"array","maxItems":100000,"minItems":2,"items":{"type":"number"}},"k":{"type":"integer","minimum":1,"maximum":16,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "Compose KAN layers; grid strictly increasing; spline_weights shape (n_out,n_in,grid_size+k-2); integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","layers"],"properties":{"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"layers":{"type":"array","maxItems":1024,"minItems":1,"items":{"type":"object","additionalProperties":false,"required":["spline_weights","grid"],"properties":{"spline_weights":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}},"grid":{"type":"array","maxItems":100000,"minItems":2,"items":{"type":"number"}},"k":{"type":"integer","minimum":1,"maximum":16,"default":3}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "init_layer".to_string(),
                description: "Zero-weight layer + uniform grid; grid_range lo < hi exclusive; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n_in","n_out"],"properties":{"n_in":{"type":"integer","minimum":1,"maximum":4096},"n_out":{"type":"integer","minimum":1,"maximum":4096},"grid_size":{"type":"integer","minimum":2,"maximum":4096,"default":5},"grid_range":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2,"default":[-1,1]},"k":{"type":"integer","minimum":1,"maximum":16,"default":3}}}),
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
