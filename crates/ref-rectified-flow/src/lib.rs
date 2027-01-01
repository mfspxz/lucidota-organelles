//! ref-rectified-flow (codon `fx`) — exact port of
//! remote-migrations/diogenes/ALGOS/rectified_flow.py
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

/// Wave143: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave143: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
fn f64_list(v: &Value, what: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{what}[{i}]: expected finite exact number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave143: exact() (2^53 bound) was bypassed via as_f64 here.
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key}: expected finite number (integers <=2^53), got {}",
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
    let a = f64_list(v, "point")?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value, what: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 rows"));
    }
    // Total-element cap from borrowed row lengths, before converting.
    let mut total = 0usize;
    for (i, r) in rows.iter().enumerate() {
        let r = r
            .as_array()
            .ok_or_else(|| err(format!("{what}[{i}]: expected array, got {}", shape(r))))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    rows.iter()
        .enumerate()
        .map(|(i, r)| f64_list(r, &format!("{what}[{i}]")))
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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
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
fn finite_mat(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    if m.iter().flatten().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} overflow: non-finite output")));
    }
    Ok(())
}

fn mat_shape(m: &[Vec<f64>], what: &str) -> Result<(usize, usize), OrganelleError> {
    if m.is_empty() || m[0].is_empty() || m.iter().any(|r| r.len() != m[0].len()) {
        return Err(err(format!(
            "{what} must be a non-empty rectangular matrix"
        )));
    }
    Ok((m.len(), m[0].len()))
}
fn same_shape(a: &[Vec<f64>], b: &[Vec<f64>]) -> Result<(), OrganelleError> {
    if mat_shape(a, "x0")? != mat_shape(b, "x1")? {
        return Err(err("matrices must have identical shape"));
    }
    Ok(())
}
struct Velocity {
    a: Vec<Vec<f64>>,
    c: Option<Vec<f64>>,
    d: Option<Vec<f64>>,
}
fn parse_velocity(input: &Value, dim: usize) -> Result<Velocity, OrganelleError> {
    // Wave111: A/c/d were re-parsed from JSON on every solver step.
    let a = matrix(field(input, "A")?, "A")?;
    if mat_shape(&a, "A")? != (dim, dim) {
        return Err(err("A must be square with dimension matching x0"));
    }
    let mut parsed = Velocity {
        a,
        c: None,
        d: None,
    };
    for key in ["c", "d"] {
        if input.get(key).is_some() {
            let w = f64_list(&input[key], key)?;
            if w.len() != dim {
                return Err(err(format!("{key} length must match x0")));
            }
            if key == "c" {
                parsed.c = Some(w);
            } else {
                parsed.d = Some(w);
            }
        }
    }
    Ok(parsed)
}
fn velocity(p: &Velocity, z: &[f64], t: f64) -> Vec<f64> {
    // v(z,t) = A z + c*t + d. Wave111: row products summed in input
    // order rounded genuine tiny terms against a huge head term.
    let mut v: Vec<f64> =
        p.a.iter()
            .map(|row| {
                let mut terms: Vec<f64> = row.iter().zip(z).map(|(a, b)| a * b).collect();
                terms.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
                // Wave143: sorted plain sum still overflowed on
                // cancelling huge terms; scale by the largest term.
                let scale = terms.iter().map(|t| t.abs()).fold(0.0f64, f64::max);
                if scale == 0.0 || !scale.is_finite() {
                    terms.iter().sum()
                } else {
                    scale * terms.iter().map(|t| t / scale).sum::<f64>()
                }
            })
            .collect();
    if let Some(w) = &p.c {
        for i in 0..v.len() {
            v[i] += w[i] * t;
        }
    }
    if let Some(w) = &p.d {
        for i in 0..v.len() {
            v[i] += w[i];
        }
    }
    v
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "interpolant" => {
            check_fields(input, &["x0", "x1", "t"])?;
            let x0 = matrix(field(input, "x0")?, "x0")?;
            let x1 = matrix(field(input, "x1")?, "x1")?;
            same_shape(&x0, &x1)?;
            let t = f64_list(field(input, "t")?, "t")?;
            if t.len() != x0.len() {
                return Err(err("t length must match rows"));
            }
            let out: Vec<Vec<f64>> = x0
                .iter()
                .zip(&x1)
                .zip(&t)
                .map(|((a, b), ti)| {
                    a.iter()
                        .zip(b)
                        .map(|(u, v)| {
                            let direct = ti * v + (1.0 - ti) * u;
                            if direct.is_finite() {
                                nz(direct)
                            } else {
                                // Scaled fallback: direct overflowed
                                // although x_t itself is finite (x0==x1).
                                let s = u.abs().max(v.abs());
                                if s == 0.0 {
                                    0.0
                                } else {
                                    nz(s * ((u / s) + ti * ((v / s) - (u / s))))
                                }
                            }
                        })
                        .collect()
                })
                .collect();
            finite_mat(&out, "x_t")?;
            Ok(serde_json::json!({"x_t": out}))
        }
        "target" => {
            check_fields(input, &["x0", "x1"])?;
            let x0 = matrix(field(input, "x0")?, "x0")?;
            let x1 = matrix(field(input, "x1")?, "x1")?;
            same_shape(&x0, &x1)?;
            let out: Vec<Vec<f64>> = x0
                .iter()
                .zip(&x1)
                .map(|(a, b)| a.iter().zip(b).map(|(u, v)| nz(v - u)).collect())
                .collect();
            finite_mat(&out, "target")?;
            Ok(serde_json::json!({"target": out}))
        }
        "loss" => {
            check_fields(input, &["v_pred", "x0", "x1"])?;
            let vp = matrix(field(input, "v_pred")?, "v_pred")?;
            let x0 = matrix(field(input, "x0")?, "x0")?;
            let x1 = matrix(field(input, "x1")?, "x1")?;
            same_shape(&x0, &x1)?;
            if mat_shape(&vp, "v_pred")? != mat_shape(&x0, "x0")? {
                return Err(err("v_pred shape must match x0/x1"));
            }
            let mut diffs: Vec<f64> = Vec::new();
            for i in 0..vp.len() {
                for j in 0..vp[i].len() {
                    diffs.push(vp[i][j] - (x1[i][j] - x0[i][j]));
                }
            }
            let n = diffs.len();
            // Wave111: squared terms summed in input order lost
            // genuine tiny terms against a huge head term.
            let mut squares: Vec<f64> = diffs.iter().map(|d| d * d).collect();
            squares.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
            let s: f64 = squares.iter().sum();
            let direct = s / n as f64;
            let loss = if direct.is_finite() {
                direct
            } else {
                // Scaled mean square: raw squares overflowed although
                // the mean over many elements is finite.
                let scale = diffs.iter().map(|d| d.abs()).fold(0.0f64, f64::max);
                if scale == 0.0 || !scale.is_finite() {
                    direct
                } else {
                    let mut scaled: Vec<f64> = diffs.iter().map(|d| (d / scale).powi(2)).collect();
                    scaled.sort_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
                    let mean_scaled: f64 = scaled.iter().sum::<f64>() / n as f64;
                    (scale * mean_scaled.sqrt()).powi(2)
                }
            };
            if !loss.is_finite() {
                return Err(err("loss overflow: non-finite output"));
            }
            Ok(serde_json::json!({"loss": nz(loss)}))
        }
        "euler" | "midpoint" => {
            check_fields(input, &["x0", "A", "c", "d", "steps"])?;
            let steps = match input.get("steps") {
                None => 10,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (1..=100_000).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "steps: expected integer in 1..=100000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            // Optionals c/d validated before x0/A so mistyped c/d are
            // not masked by malformed required fields.
            for key in ["c", "d"] {
                if let Some(v) = input.get(key) {
                    f64_list(v, key)?;
                }
            }
            let dt = 1.0 / steps as f64;
            let mut z = f64_list(field(input, "x0")?, "x0")?;
            if z.is_empty() {
                return Err(err("x0 must not be empty"));
            }
            if steps as u128 * (z.len() as u128).pow(2) > 10_000_000 {
                return Err(err("work cap: steps * dim^2 exceeds 10000000"));
            }
            let vel = parse_velocity(input, z.len())?;
            let mut traj = vec![z.clone()];
            for k in 0..steps {
                let t = k as f64 * dt;
                if op == "euler" {
                    let v = velocity(&vel, &z, t);
                    z = z.iter().zip(&v).map(|(zi, vi)| zi + dt * vi).collect();
                } else {
                    let k1 = velocity(&vel, &z, t);
                    let z2: Vec<f64> = z.iter().zip(&k1).map(|(zi, vi)| zi + dt * vi).collect();
                    let k2 = velocity(&vel, &z2, t + dt);
                    z = z
                        .iter()
                        .zip(&k1)
                        .zip(&k2)
                        .map(|((zi, a), b)| {
                            let direct = zi + 0.5 * dt * (a + b);
                            if direct.is_finite() {
                                direct
                            } else {
                                // k1+k2 overflowed although dt*(k1+k2)/2
                                // is finite.
                                zi + (0.5 * dt * a + 0.5 * dt * b)
                            }
                        })
                        .collect();
                }
                if z.iter().any(|x| !x.is_finite()) {
                    return Err(err("trajectory overflow: non-finite state"));
                }
                z = z.iter().map(|x| nz(*x)).collect();
                traj.push(z.clone());
            }
            Ok(serde_json::json!({"trajectory": traj}))
        }
        "straightness" => {
            check_fields(input, &["trajectory"])?;
            let traj = matrix(field(input, "trajectory")?, "trajectory")?;
            mat_shape(&traj, "trajectory")?;
            // Wave111: a single point has no segments/chord; 1.0 was
            // reported vacuously.
            if traj.len() < 2 {
                return Err(err("trajectory must have at least two points"));
            }
            // half-differences + max-scaled norms: raw diff/norm overflow
            // at 1e308 scale (inf/inf = NaN -> null before)
            let scaled_norm = |d: &[f64]| -> f64 {
                let m = d.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
                if m == 0.0 {
                    0.0
                } else {
                    m * d.iter().map(|x| (x / m).powi(2)).sum::<f64>().sqrt()
                }
            };
            let half_diff = |a: &[f64], b: &[f64]| -> Vec<f64> {
                a.iter().zip(b).map(|(x, y)| x * 0.5 - y * 0.5).collect()
            };
            let segs: Vec<f64> = traj
                .windows(2)
                .map(|w| scaled_norm(&half_diff(&w[1], &w[0])))
                .collect();
            let chord = scaled_norm(&half_diff(&traj[traj.len() - 1], &traj[0]));
            let mx = segs.iter().cloned().fold(0.0f64, f64::max);
            let v = if mx > 0.0 {
                (chord / mx) / segs.iter().map(|s| s / mx).sum::<f64>()
            } else {
                1.0
            };
            Ok(serde_json::json!({"straightness": nz(v.clamp(0.0, 1.0))}))
        }
        "sample_t" => {
            check_fields(input, &[])?;
            Err(err(
                "numpy RNG sample_t not ported; supply explicit t values",
            ))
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
        name: "rectified-flow".to_string(),
        codon: "fx".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference rectified flow organelle (ALGOS rectified_flow.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "interpolant".to_string(),
                description: "t*x1+(1-t)*x0 rows; x0/x1 identical shape, t length matches rows, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x0","x1","t"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"x1":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"t":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "target".to_string(),
                description: "x1-x0; identical shape, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x0","x1"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"x1":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "loss".to_string(),
                description: "Mean squared velocity error; identical shape, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["v_pred","x0","x1"],"properties":{"v_pred":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"x1":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "euler".to_string(),
                description: "Euler solve, affine v(z,t)=A z + c t + d; steps default 10, c/d length must match x0, A square matching x0, 10000000 work cap, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x0","A"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"A":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"c":{"type":"array","maxItems":100000,"items":{"type":"number"}},"d":{"type":"array","maxItems":100000,"items":{"type":"number"}},"steps":{"type":"integer","minimum":1,"maximum":100000,"default":10}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "midpoint".to_string(),
                description: "Midpoint solve, affine v; steps default 10, c/d length must match x0, A square matching x0, 10000000 work cap, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x0","A"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"A":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"c":{"type":"array","maxItems":100000,"items":{"type":"number"}},"d":{"type":"array","maxItems":100000,"items":{"type":"number"}},"steps":{"type":"integer","minimum":1,"maximum":100000,"default":10}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "straightness".to_string(),
                description: "Chord/arc straightness; trajectory at least two points, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["trajectory"],"properties":{"trajectory":{"type":"array","minItems":2,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sample_t".to_string(),
                description: "numpy RNG sample (rejected); sample_t always rejected".to_string(),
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
