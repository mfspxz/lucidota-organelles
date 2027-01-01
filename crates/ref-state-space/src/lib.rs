//! ref-state-space (codon `sd`) — exact port of
//! remote-migrations/diogenes/ALGOS/state_space_duality.py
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

/// Wave147: extended invisible set (variation selectors incl.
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
/// Wave147: name the actual JSON shape; missing vs null vs mistyped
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
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    let total: usize = rows
        .iter()
        .map(|r| r.as_array().map_or(0, |a| a.len()))
        .sum();
    if rows.len() > 100_000 || total > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    rows.iter()
        .enumerate()
        .map(|(ri, r)| f64_list_named(r, &format!("{name}[{ri}]")))
        .collect()
}

/// Wave147: Neumaier compensated sum; ascending plain sum still lost
/// cancelling terms ([1, 1e16, -1e16] gave 0 instead of 1).
fn neumaier_sum(terms: &[f64]) -> f64 {
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for &t in terms {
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
    // Borrowed shape cap before converting any entry: a mistyped entry
    // masked the cap error.
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    let total: usize = rows
        .iter()
        .map(|r| r.as_array().map_or(0, |a| a.len()))
        .sum();
    if rows.len() > 100_000 || total > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    rows.iter().map(f64_list).collect()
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
fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    // Wave112: terms summed in input order lost small terms against a
    // large head term (1e16 + 100x1 - 1e16 = 0); ascending order.
    let mut terms: Vec<f64> = a.iter().zip(b).map(|(u, v)| u * v).collect();
    terms.sort_by(|x, y| {
        x.abs()
            .partial_cmp(&y.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let direct: f64 = neumaier_sum(&terms);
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
    let s: f64 = neumaier_sum(&scaled);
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
                .map(|j| {
                    let col: Vec<f64> = b.iter().map(|brow| brow[j]).collect();
                    scaled_dot(row, &col)
                })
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

fn seq3_named(v: &Value, name: &str) -> Result<Vec<Vec<Vec<f64>>>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 entries")));
    }
    let total: usize = a
        .iter()
        .filter_map(|m| m.as_array())
        .flat_map(|m| m.iter())
        .map(|r| r.as_array().map_or(0, |row| row.len()))
        .sum();
    if total > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    a.iter()
        .enumerate()
        .map(|(i, m)| matrix_named(m, &format!("{name}[{i}]")))
        .collect()
}
fn dims(m: &[Vec<f64>], what: &str) -> Result<(usize, usize), OrganelleError> {
    if m.is_empty() || m[0].is_empty() || m.iter().any(|r| r.len() != m[0].len()) {
        return Err(err(format!(
            "{what} must be a non-empty rectangular matrix"
        )));
    }
    Ok((m.len(), m[0].len()))
}
/// Validate A (state x state), B (state x input), C (output x state);
/// returns (state, input, output).
fn ssm_dims(
    a: &[Vec<f64>],
    b: &[Vec<f64>],
    c: &[Vec<f64>],
) -> Result<(usize, usize, usize), OrganelleError> {
    let (state, a_cols) = dims(a, "A")?;
    let (b_rows, input) = dims(b, "B")?;
    let (output, c_cols) = dims(c, "C")?;
    if a_cols != state || b_rows != state || c_cols != state {
        return Err(err(
            "A/B/C dimensions inconsistent (A square, B/C share state dim)",
        ));
    }
    Ok((state, input, output))
}
fn semiseparable(
    a_seq: &[Vec<Vec<f64>>],
    b_seq: &[Vec<Vec<f64>>],
    c_seq: &[Vec<Vec<f64>>],
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let t = a_seq.len();
    if t == 0 || b_seq.len() != t || c_seq.len() != t {
        return Err(err("A_seq/B_seq/C_seq must be non-empty with equal length"));
    }
    let mut state_dim = None;
    for i in 0..t {
        let (state, input, output) = ssm_dims(&a_seq[i], &b_seq[i], &c_seq[i])?;
        if input != 1 || output != 1 {
            return Err(err("semiseparable requires B state x 1 and C 1 x state"));
        }
        match state_dim {
            None => state_dim = Some(state),
            Some(d) if d != state => {
                return Err(err("state dimension must be constant across sequence"));
            }
            _ => {}
        }
    }
    let state_dim = state_dim.unwrap();
    // Work is ~t^3 matmuls of state_dim^3.
    let work = (t as u128).pow(3) * (state_dim as u128).pow(3);
    if work > 10_000_000 {
        return Err(err("semiseparable work exceeds cap"));
    }
    let mut m = vec![vec![0.0; t]; t];
    for i in 0..t {
        for j in 0..=i {
            let mut p: Vec<Vec<f64>> = (0..state_dim)
                .map(|r| {
                    (0..state_dim)
                        .map(|c| if r == c { 1.0 } else { 0.0 })
                        .collect()
                })
                .collect();
            for a in &a_seq[j + 1..=i] {
                p = matmul(a, &p);
            }
            // (C_i @ P @ B_j).squeeze(): C (1,state), B (state,1)
            let cp = matmul(&c_seq[i], &p);
            m[i][j] = matmul(&cp, &b_seq[j])[0][0];
        }
    }
    Ok(m)
}
fn sequential(input: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // Optional h0 first: mistyped h0 was masked by malformed requireds.
    let h0 = match input.get("h0") {
        Some(v) => Some(f64_list_named(v, "h0")?),
        None => None,
    };
    let x_seq = matrix_named(field(input, "x_seq")?, "x_seq")?;
    let a = matrix_named(field(input, "A")?, "A")?;
    let b = matrix_named(field(input, "B")?, "B")?;
    let c = matrix_named(field(input, "C")?, "C")?;
    let (state, input_dim, _) = ssm_dims(&a, &b, &c)?;
    if x_seq.is_empty() || x_seq.iter().any(|x| x.len() != input_dim) {
        return Err(err(
            "x_seq must be non-empty with rows matching B input dim",
        ));
    }
    let mut h = match h0 {
        Some(h0) => {
            if h0.len() != state {
                return Err(err("h0 length must match state dim"));
            }
            h0
        }
        None => vec![0.0; state],
    };
    let (out_dim, _) = dims(&c, "C")?;
    let work = (x_seq.len() as u128)
        * (state as u128)
        * (state as u128 + input_dim as u128 + out_dim as u128);
    if work > 10_000_000 {
        return Err(err("sequential work exceeds cap"));
    }
    let mut out = Vec::new();
    for x in &x_seq {
        let ah = matvec(&a, &h);
        let bx = matvec(&b, x);
        h = ah.iter().zip(&bx).map(|(u, v)| u + v).collect();
        out.push(matvec(&c, &h));
    }
    Ok(out)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "step" => &["h", "x", "A", "B", "C"],
        "sequential" => &["x_seq", "A", "B", "C", "h0"],
        "semiseparable" => &["A_seq", "B_seq", "C_seq"],
        "parallel" => &["x_seq", "A_seq", "B_seq", "C_seq"],
        "verify_duality" => &["x_seq", "A", "B", "C", "tol", "h0"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "step" => {
            let h = f64_list_named(field(input, "h")?, "h")?;
            let x = f64_list_named(field(input, "x")?, "x")?;
            let a = matrix_named(field(input, "A")?, "A")?;
            let b = matrix_named(field(input, "B")?, "B")?;
            let c = matrix_named(field(input, "C")?, "C")?;
            let (state, input_dim, _) = ssm_dims(&a, &b, &c)?;
            if h.len() != state || x.len() != input_dim {
                return Err(err("h/x lengths must match state/input dims"));
            }
            let ah = matvec(&a, &h);
            let bx = matvec(&b, &x);
            let h_new: Vec<f64> = ah.iter().zip(&bx).map(|(u, v)| u + v).collect();
            finite_vec(&h_new, "h_new")?;
            let y = matvec(&c, &h_new);
            finite_vec(&y, "y")?;
            Ok(serde_json::json!({"h_new": nz_vec(&h_new),
                "y": nz_vec(&y)}))
        }
        "sequential" => {
            let y = sequential(input)?;
            finite_mat(&y, "Y")?;
            Ok(serde_json::json!({"Y": nz_mat(&y)}))
        }
        "semiseparable" => {
            let m = semiseparable(
                &seq3_named(field(input, "A_seq")?, "A_seq")?,
                &seq3_named(field(input, "B_seq")?, "B_seq")?,
                &seq3_named(field(input, "C_seq")?, "C_seq")?,
            )?;
            finite_mat(&m, "M")?;
            Ok(serde_json::json!({"M": nz_mat(&m)}))
        }
        "parallel" => {
            // Wave112: x_seq shape checked before the semiseparable
            // work; a malformed A_seq masked the x_seq shape error.
            let x_seq = matrix_named(field(input, "x_seq")?, "x_seq")?;
            if let Some(a_seq) = input["A_seq"].as_array() {
                if x_seq.len() != a_seq.len() || x_seq.iter().any(|x| x.len() != 1) {
                    return Err(err("x_seq must have one scalar row per sequence step"));
                }
            }
            let m = semiseparable(
                &seq3_named(field(input, "A_seq")?, "A_seq")?,
                &seq3_named(field(input, "B_seq")?, "B_seq")?,
                &seq3_named(field(input, "C_seq")?, "C_seq")?,
            )?;
            if x_seq.len() != m.len() || x_seq.iter().any(|x| x.len() != 1) {
                return Err(err("x_seq must have one scalar row per sequence step"));
            }
            finite_mat(&m, "M")?;
            let y = matmul(&m, &x_seq);
            finite_mat(&y, "Y")?;
            Ok(serde_json::json!({"Y": nz_mat(&y)}))
        }
        "verify_duality" => {
            let tol = num_or(input, "tol", 1e-9)?;
            if tol < 0.0 {
                return Err(err("tol must be non-negative"));
            }
            if let Some(h0) = input.get("h0") {
                let h0 = f64_list_named(h0, "h0")?;
                if h0.iter().any(|v| *v != 0.0) {
                    return Err(err(
                        "parallel form assumes h0 = 0; nonzero h0 not supported",
                    ));
                }
            }
            let a = matrix_named(field(input, "A")?, "A")?;
            let b = matrix_named(field(input, "B")?, "B")?;
            let c = matrix_named(field(input, "C")?, "C")?;
            let (_, input_dim, output_dim) = ssm_dims(&a, &b, &c)?;
            if input_dim != 1 || output_dim != 1 {
                return Err(err("duality requires B state x 1 and C 1 x state"));
            }
            let y_seq = sequential(input)?;
            let x_seq = matrix_named(field(input, "x_seq")?, "x_seq")?;
            let t = x_seq.len();
            let a_seq = vec![a; t];
            let b_seq = vec![b; t];
            let c_seq = vec![c; t];
            let y_par = matmul(&semiseparable(&a_seq, &b_seq, &c_seq)?, &x_seq);
            // Overflow in either form made inf-inf=NaN, which f64::max
            // dropped, reporting max_err=0/passed on garbage.
            finite_mat(&y_seq, "Y_seq")?;
            finite_mat(&y_par, "Y_par")?;
            let max_err = y_seq
                .iter()
                .zip(&y_par)
                .flat_map(|(a, b)| a.iter().zip(b).map(|(u, v)| (u - v).abs()))
                .fold(0.0, f64::max);
            if !max_err.is_finite() {
                return Err(err("max_err not finite"));
            }
            Ok(
                serde_json::json!({"Y_seq": nz_mat(&y_seq), "Y_par": nz_mat(&y_par),
                "max_err": nz(max_err),
                "passed": max_err <= tol}),
            )
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "state-space".to_string(),
        codon: "sd".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference state-space duality organelle (ALGOS state_space_duality.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "step".to_string(),
                description: "SSM step h,y; integers within 2^53; A square B/C share state dim; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["h","x","A","B","C"],"properties":{"h":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"x":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}},"A":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"B":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"C":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sequential".to_string(),
                description: "Sequential SSM outputs; h0 default zero; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x_seq","A","B","C"],"properties":{"x_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"A":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"B":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"C":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"h0":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "semiseparable".to_string(),
                description: "Semiseparable matrix M; semiseparable B state x 1 and C 1 x state; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["A_seq","B_seq","C_seq"],"properties":{"A_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}},"B_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}},"C_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "parallel".to_string(),
                description: "Parallel form M@x_seq; semiseparable B state x 1 and C 1 x state; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x_seq","A_seq","B_seq","C_seq"],"properties":{"x_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"A_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}},"B_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}},"C_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "verify_duality".to_string(),
                description: "Sequential vs parallel, explicit matrices; tol >= 0; h0 default zero; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x_seq","A","B","C"],"properties":{"x_seq":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"A":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"B":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"C":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"tol":{"type":"number","minimum":0,"default":1e-09},"h0":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}}}),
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
