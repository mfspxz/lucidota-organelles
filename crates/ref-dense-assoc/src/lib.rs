//! ref-dense-assoc (codon `da`) — exact port of
//! remote-migrations/diogenes/ALGOS/dense_associative_memory.py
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
fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before conversion: >2^53 would round.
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
    let rows = v.as_array().ok_or_else(|| {
        err(format!(
            "{name} must be a matrix (array of number arrays), got {}",
            shape(v)
        ))
    })?;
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
        .map(|row| sum_ascending(row.iter().zip(x).map(|(a, b)| a * b).collect()))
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
    sum_ascending(a.iter().zip(b).map(|(x, y)| x * y).collect())
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn nz_vec(v: Vec<f64>) -> Vec<f64> {
    v.into_iter().map(nz).collect()
}
fn nz_mat(m: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    m.into_iter().map(nz_vec).collect()
}

fn sum_ascending(mut terms: Vec<f64>) -> f64 {
    // Wave113: input-order summation lost small genuine terms between
    // large cancelling ones (1e16 + 100x1 - 1e16 gave 0).
    // Wave146: ascending plain sum still lost [1, 1e16, -1e16] -> 0;
    // Neumaier compensation preserves the small term.
    terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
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
fn softmax(z: &[f64]) -> Vec<f64> {
    let m = z.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = z.iter().map(|v| (v - m).exp()).collect();
    let s: f64 = e.iter().sum();
    e.iter().map(|v| v / s).collect()
}
fn weights(beta: f64, a: &[f64], rows: &[Vec<f64>]) -> Vec<f64> {
    let scores: Vec<f64> = matvec(rows, a).iter().map(|s| beta * s).collect();
    if scores.iter().all(|s| s.is_finite()) {
        return softmax(&scores);
    }
    // Scaled softmax: beta*dot overflowed to inf and inf-inf gave NaN
    // weights although the limiting weights are well defined.
    let sa = a.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
    let sr = rows
        .iter()
        .flatten()
        .map(|x| x.abs())
        .fold(0.0f64, f64::max);
    if sa == 0.0 || sr == 0.0 {
        return vec![1.0 / rows.len() as f64; rows.len()];
    }
    let d: Vec<f64> = rows
        .iter()
        .map(|row| {
            sum_ascending(
                row.iter()
                    .zip(a)
                    .map(|(r, x)| (r / sr) * (x / sa))
                    .collect(),
            )
        })
        .collect();
    let dmax = d.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let f = beta * sa * sr;
    let e: Vec<f64> = d
        .iter()
        .map(|di| {
            if *di == dmax {
                1.0
            } else {
                (f * (di - dmax)).exp()
            }
        })
        .collect();
    let s: f64 = e.iter().sum();
    e.iter().map(|v| v / s).collect()
}
fn update(xi: &[f64], m: &[Vec<f64>], beta: f64) -> Vec<f64> {
    let w = weights(beta, xi, m);
    (0..xi.len())
        .map(|j| sum_ascending(m.iter().zip(&w).map(|(row, wi)| row[j] * wi).collect()))
        .collect()
}
fn checked_matrix(v: &Value, what: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    // Shape/caps decided on borrowed input before converting elements.
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    if rows.is_empty() || rows.len() > 4096 {
        return Err(err(format!("{what} rows must be in 1..=4096")));
    }
    let mut total = 0usize;
    for r in rows {
        let r = r
            .as_array()
            .ok_or_else(|| err("matrix (array of number arrays) required"))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err(format!("{what} exceeds 100000 elements")));
        }
    }
    let d = rows[0].as_array().unwrap().len();
    if d == 0
        || d > 4096
        || rows
            .iter()
            .any(|r| r.as_array().map(|a| a.len()) != Some(d))
    {
        return Err(err(format!(
            "{what} must be rectangular, row length 1..=4096"
        )));
    }
    matrix_named(v, what)
}
fn finite(x: f64, what: &str) -> Result<f64, OrganelleError> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(err(format!("{what} not finite")))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "energy" | "update" => &["xi", "M", "beta"],
        "retrieve" => &["xi", "M", "beta", "steps", "tol"],
        "capacity" => &["d"],
        "attention" => &["Q", "K", "V", "beta"],
        "store_patterns" => &["patterns", "noise"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    let beta = num_or(input, "beta", 1.0)?;
    if matches!(op, "energy" | "update" | "retrieve" | "attention") && !(beta > 0.0 && beta <= 1e6)
    {
        return Err(err("beta must be in (0, 1e6]"));
    }
    match op {
        "energy" => {
            let xi = f64_list_named(field(input, "xi")?, "xi")?;
            let m = checked_matrix(field(input, "M")?, "M")?;
            if xi.is_empty() || m[0].len() != xi.len() {
                return Err(err("xi length must match M row length"));
            }
            let scores: Vec<f64> = matvec(&m, &xi).iter().map(|s| beta * s).collect();
            let direct = if scores.iter().all(|v| v.is_finite()) {
                let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let lse = mx + scores.iter().map(|s| (s - mx).exp()).sum::<f64>().ln();
                let e = -lse / beta + 0.5 * dot(&xi, &xi);
                if e.is_finite() {
                    Some(e)
                } else {
                    None
                }
            } else {
                None
            };
            let energy = match direct {
                Some(e) => e,
                None => {
                    // Scaled energy: -lse/beta and 0.5|xi|^2 can each
                    // overflow while their difference is finite.
                    let a = xi.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
                    if a == 0.0 {
                        finite(-(m.len() as f64).ln() / beta, "energy")?
                    } else {
                        let b = m.iter().flatten().map(|x| x.abs()).fold(0.0f64, f64::max);
                        let d: Vec<f64> = if b == 0.0 {
                            vec![0.0; m.len()]
                        } else {
                            m.iter()
                                .map(|row| {
                                    sum_ascending(
                                        row.iter()
                                            .zip(&xi)
                                            .map(|(r, x)| (r / b) * (x / a))
                                            .collect(),
                                    )
                                })
                                .collect()
                        };
                        let dmax = d.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                        let f = beta * a * b;
                        let l = d
                            .iter()
                            .map(|di| {
                                if *di == dmax {
                                    1.0
                                } else {
                                    (f * (di - dmax)).exp()
                                }
                            })
                            .sum::<f64>()
                            .ln();
                        let u2: f64 = xi.iter().map(|x| (x / a).powi(2)).sum();
                        let scaled = -(b / a) * dmax - ((l / a) / a) / beta + 0.5 * u2;
                        if scaled == 0.0 {
                            0.0
                        } else {
                            finite((scaled * a) * a, "energy")?
                        }
                    }
                }
            };
            Ok(serde_json::json!({"energy": nz(energy)}))
        }
        "update" => {
            let xi = f64_list_named(field(input, "xi")?, "xi")?;
            let m = checked_matrix(field(input, "M")?, "M")?;
            if xi.is_empty() || m[0].len() != xi.len() {
                return Err(err("xi length must match M row length"));
            }
            let out = update(&xi, &m, beta);
            if out.iter().any(|v| !v.is_finite()) {
                return Err(err("update not finite"));
            }
            Ok(serde_json::json!({"xi": nz_vec(out)}))
        }
        "retrieve" => {
            // Optionals first: mistyped steps/tol masked by malformed xi/M.
            let steps = match input.get("steps") {
                None => 10,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (1..=100_000).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "steps must be an integer in 1..=100000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let tol = num_or(input, "tol", 1e-6)?;
            if !(tol > 0.0 && tol <= 1e6) {
                return Err(err("tol must be in (0, 1e6]"));
            }
            let mut xi = f64_list_named(field(input, "xi")?, "xi")?;
            let m = checked_matrix(field(input, "M")?, "M")?;
            if xi.is_empty() || m[0].len() != xi.len() {
                return Err(err("xi length must match M row length"));
            }
            if (steps as usize)
                .saturating_mul(m.len())
                .saturating_mul(xi.len())
                > 10_000_000
            {
                return Err(err("retrieve work exceeds 10000000"));
            }
            let (mut done, mut converged) = (steps, false);
            for step in 1..=steps {
                let new = update(&xi, &m, beta);
                let delta = new
                    .iter()
                    .zip(&xi)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                if new.iter().any(|v| !v.is_finite()) {
                    return Err(err("retrieve iterate not finite"));
                }
                xi = new;
                if delta <= tol {
                    done = step;
                    converged = true;
                    break;
                }
            }
            Ok(serde_json::json!({"xi": nz_vec(xi), "steps": done,
                "converged": converged}))
        }
        "capacity" => {
            let d = num(input, "d")?;
            if d != d.trunc() || !(1.0..=1000.0).contains(&d) {
                return Err(err("d must be an integer in 1..=1000"));
            }
            Ok(serde_json::json!({"capacity": nz(finite((d / 2.0).exp(), "capacity")?)}))
        }
        "attention" => {
            let q = checked_matrix(field(input, "Q")?, "Q")?;
            let k = checked_matrix(field(input, "K")?, "K")?;
            let v = checked_matrix(field(input, "V")?, "V")?;
            if q[0].len() != k[0].len() || k.len() != v.len() {
                return Err(err("Q/K row lengths and K/V row counts must match"));
            }
            if q.len()
                .saturating_mul(k.len())
                .saturating_mul(q[0].len() + v[0].len())
                > 10_000_000
            {
                return Err(err("attention work exceeds 10000000"));
            }
            let d = q.first().map_or(0, |r| r.len()) as f64;
            let b = if input.get("beta").is_some() {
                beta
            } else {
                1.0 / d.sqrt()
            };
            let out: Vec<Vec<f64>> = q
                .iter()
                .map(|row| {
                    let w = weights(b, row, &k);
                    (0..v.first().map_or(0, |r| r.len()))
                        .map(|j| {
                            sum_ascending(v.iter().zip(&w).map(|(vr, wi)| vr[j] * wi).collect())
                        })
                        .collect()
                })
                .collect();
            if out.iter().flatten().any(|x| !x.is_finite()) {
                return Err(err("attention output not finite"));
            }
            Ok(serde_json::json!({"output": nz_mat(out)}))
        }
        "store_patterns" => {
            let p = checked_matrix(field(input, "patterns")?, "patterns")?;
            let n = checked_matrix(field(input, "noise")?, "noise")?;
            if p.len() != n.len() || p[0].len() != n[0].len() {
                return Err(err("patterns and noise shapes must match"));
            }
            let out: Vec<Vec<f64>> = p
                .iter()
                .zip(&n)
                .map(|(pr, nr)| pr.iter().zip(nr).map(|(a, b)| a + b).collect())
                .collect();
            if out.iter().flatten().any(|x| !x.is_finite()) {
                return Err(err("stored patterns not finite"));
            }
            Ok(serde_json::json!({"patterns": nz_mat(out)}))
        }
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "dense-assoc".to_string(),
        codon: "da".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference dense associative memory organelle (ALGOS dense_associative_memory.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "energy".to_string(),
                description: "Modern Hopfield energy; beta in (0,1000000] exclusive; xi length matches M row length; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["xi","M"],"properties":{"xi":{"type":"array","maxItems":100000,"items":{"type":"number"}},"M":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"beta":{"type":"number","description":"beta in (0,1000000] exclusive; integers within 2^53","minimum":0,"maximum":1000000,"default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "One retrieval update; beta in (0,1000000] exclusive; xi length matches M row length; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["xi","M"],"properties":{"xi":{"type":"array","maxItems":100000,"items":{"type":"number"}},"M":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"beta":{"type":"number","description":"beta in (0,1000000] exclusive; integers within 2^53","minimum":0,"maximum":1000000,"default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "retrieve".to_string(),
                description: "Iterate update to convergence; beta in (0,1000000] exclusive; tol in (0,1000000] exclusive; xi length matches M row length; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["xi","M"],"properties":{"xi":{"type":"array","maxItems":100000,"items":{"type":"number"}},"M":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"beta":{"type":"number","description":"beta in (0,1000000] exclusive; integers within 2^53","minimum":0,"maximum":1000000,"default":1},"steps":{"type":"integer","minimum":1,"maximum":100000,"default":10},"tol":{"type":"number","description":"tol in (0,1000000] exclusive","minimum":0,"maximum":1000000,"default":1e-6}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "capacity".to_string(),
                description: "Capacity estimate exp(d/2)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["d"],"properties":{"d":{"type":"integer","minimum":1,"maximum":1000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "attention".to_string(),
                description: "Attention as Hopfield; beta in (0,1000000] exclusive; integers within 2^53; 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["Q","K","V"],"properties":{"Q":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"K":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"V":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"beta":{"type":"number","description":"beta in (0,1000000] exclusive; integers within 2^53","minimum":0,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "store_patterns".to_string(),
                description: "Patterns plus supplied noise".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["patterns","noise"],"properties":{"patterns":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}},"noise":{"type":"array","maxItems":4096,"items":{"type":"array","maxItems":4096,"items":{"type":"number"}}}}}),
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
