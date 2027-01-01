//! ref-ttt-linear (codon `tl`) — exact port of
//! remote-migrations/diogenes/ALGOS/ttt_linear.py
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

/// Wave139: extended invisible set (variation selectors incl.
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
/// Wave139: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave139: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 would round silently through f64; refuse them.
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    // Wave139: element index+type; missing/null/mistyped distinct,
    // integers beyond 2^53 named instead of rounded.
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: expected finite number (integers <=2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "values")
}
fn matrix_len(v: &Value) -> Option<usize> {
    // Element count from array shape only, before converting values.
    v.as_array().map(|rows| {
        rows.iter()
            .map(|r| r.as_array().map_or(1, |a| a.len()))
            .sum()
    })
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave139: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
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
    // Wave139: missing vs null vs mistyped distinct.
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}

fn finite(v: f64, what: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() {
        Ok(if v == 0.0 { 0.0 } else { v })
    } else {
        Err(err(format!("{what} overflowed to non-finite")))
    }
}
fn check_shape(w: &[Vec<f64>], x: &[f64]) -> Result<(), OrganelleError> {
    if w.is_empty() || x.is_empty() {
        return Err(err("W and x must be non-empty"));
    }
    if w.iter().any(|row| row.len() != x.len()) {
        return Err(err("every W row must have exactly x.len() entries"));
    }
    Ok(())
}
/// Wave104: exponent-aligned dot product. Naive products each
/// overflowed to inf while their sum is finite (1e308*10 -
/// 1e308*10 = 0 was reported non-finite); genuine overflow
/// still yields non-finite and is rejected by `finite`.
fn scaled_dot(row: &[f64], x: &[f64]) -> f64 {
    let mut terms: Vec<(f64, i32)> = Vec::new();
    for (a, b) in row.iter().zip(x) {
        if *a == 0.0 || *b == 0.0 {
            continue;
        }
        let ea = a.abs().log2().floor() as i32;
        let eb = b.abs().log2().floor() as i32;
        let m = (a / f64::exp2(ea as f64)) * (b / f64::exp2(eb as f64));
        terms.push((m, ea + eb));
    }
    if terms.is_empty() {
        return 0.0;
    }
    let emax = terms.iter().map(|t| t.1).max().unwrap();
    let sum: f64 = terms
        .iter()
        .map(|(m, e)| m * f64::exp2((e - emax) as f64))
        .sum();
    // Split the rescale so an intermediate 2^emax overflow does
    // not lose a finite cancelled result.
    let half = emax / 2;
    sum * f64::exp2(half as f64) * f64::exp2((emax - half) as f64)
}
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    w.iter()
        .map(|row| {
            let naive: f64 = row.iter().zip(x).map(|(a, b)| a * b).sum();
            finite(
                if naive.is_finite() {
                    naive
                } else {
                    scaled_dot(row, x)
                },
                "matvec",
            )
        })
        .collect()
}
fn residual(input: &Value, w: &[Vec<f64>], x: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let pred = matvec(w, x)?;
    let target = if input.get("target").is_some() {
        let target = f64_list_named(&input["target"], "target")?;
        if target.len() != w.len() {
            return Err(err("target must have exactly one entry per W row"));
        }
        target
    } else {
        x.to_vec()
    };
    if target.len() != pred.len() {
        return Err(err("target length must match W rows"));
    }
    pred.iter()
        .zip(&target)
        .map(|(p, t)| finite(p - t, "residual"))
        .collect()
}
fn grad(input: &Value, w: &[Vec<f64>], x: &[f64]) -> Result<Vec<Vec<f64>>, OrganelleError> {
    residual(input, w, x)?
        .iter()
        .map(|r| {
            x.iter()
                .map(|xi| {
                    // Wave104: 2*r overflowed before *xi could
                    // bring it back (r=1e308, xi=0.5 -> 1e308).
                    let naive = 2.0 * r * xi;
                    finite(
                        if naive.is_finite() {
                            naive
                        } else {
                            scaled_dot(&[2.0 * (*r / 2.0)], &[*xi]) * 2.0
                        },
                        "grad",
                    )
                })
                .collect()
        })
        .collect()
}
fn step(
    input: &Value,
    w: &[Vec<f64>],
    x: &[f64],
    eta: f64,
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let g = grad(input, w, x)?;
    w.iter()
        .zip(&g)
        .map(|(row, grow)| {
            row.iter()
                .zip(grow)
                .map(|(a, b)| {
                    // Wave104: eta*b overflowed while a - eta*b
                    // is finite after cancellation.
                    let naive = a - eta * b;
                    finite(
                        if naive.is_finite() {
                            naive
                        } else {
                            scaled_dot(&[*a, -eta], &[1.0, *b])
                        },
                        "step",
                    )
                })
                .collect()
        })
        .collect()
}
fn eta_of(input: &Value) -> Result<f64, OrganelleError> {
    let eta = num_or(input, "eta", 0.01)?;
    if eta < 0.0 {
        return Err(err("eta must be >= 0"));
    }
    Ok(eta)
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
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "loss" | "grad" | "step" | "forward" => {
            check_fields(input, &["W", "x", "eta", "target"])?;
            let eta = eta_of(input)?;
            if let Some(t) = input.get("target") {
                cap_len(t.as_array().map_or(0, |a| a.len()), "target")?;
                f64_list_named(t, "target")?;
            }
            field(input, "W")?;
            field(input, "x")?;
            if let Some(n) = matrix_len(&input["W"]) {
                cap_len(n, "W elements")?;
            }
            if let Some(a) = input["x"].as_array() {
                cap_len(a.len(), "x")?;
            }
            let w = matrix_named(&input["W"], "W")?;
            let x = f64_list_named(&input["x"], "x")?;
            check_shape(&w, &x)?;
            match op {
                "loss" => Ok(serde_json::json!({"loss": finite(
                    residual(input, &w, &x)?.iter().map(|r| r * r).sum::<f64>(),
                    "loss")?})),
                "grad" => Ok(serde_json::json!({"grad": grad(input, &w, &x)?})),
                "step" => Ok(serde_json::json!({"W": step(input, &w, &x, eta)?})),
                _ => {
                    let w_new = step(input, &w, &x, eta)?;
                    Ok(serde_json::json!({"h": matvec(&w_new, &x)?, "W": w_new}))
                }
            }
        }
        "sequence" => {
            check_fields(input, &["W0", "x_seq", "eta"])?;
            let eta = eta_of(input)?;
            if let Some(a) = input["x_seq"].as_array() {
                cap_len(a.len(), "x_seq")?;
            }
            if let Some(n) = matrix_len(&input["W0"]) {
                cap_len(n, "W0 elements")?;
            }
            // Work budget before conversion: each step touches every
            // W element, so steps x W elements bounds total work.
            if let (Some(a), Some(n)) = (input["x_seq"].as_array(), matrix_len(&input["W0"])) {
                if a.len().saturating_mul(n) > 10_000_000 {
                    return Err(err("sequence work exceeds 10000000 budget"));
                }
            }
            // Wave104: row shape from borrowed lengths before
            // converting (cloning) every x_seq element.
            if let (Some(rows), Some(w0)) = (input["x_seq"].as_array(), input["W0"].as_array()) {
                if let Some(dim) = w0.first().and_then(|r| r.as_array()).map(|r| r.len()) {
                    if rows
                        .iter()
                        .any(|r| r.as_array().is_some_and(|a| a.len() != dim))
                    {
                        return Err(err("x_seq row length must match W0 row length"));
                    }
                }
            }
            field(input, "x_seq")?;
            field(input, "W0")?;
            let x_seq = matrix_named(&input["x_seq"], "x_seq")?;
            let mut w = matrix_named(&input["W0"], "W0")?;
            if x_seq.is_empty() {
                return Err(err("x_seq must be non-empty"));
            }
            for x in &x_seq {
                check_shape(&w, x)?;
            }
            let mut h_all = Vec::new();
            for x in &x_seq {
                w = step(&serde_json::json!({}), &w, x, eta)?;
                h_all.push(matvec(&w, x)?);
            }
            Ok(serde_json::json!({"H": h_all, "W_final": w}))
        }
        "init" => {
            check_fields(input, &[])?;
            Err(err(
                "numpy default_rng init not ported; supply explicit W/W0",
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
        name: "ttt-linear".to_string(),
        codon: "tl".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference TTT-linear organelle (ALGOS ttt_linear.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "loss".to_string(),
                description: "TTT reconstruction loss".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"W":{"type":"array","maxItems":100000,"description":"handler-enforced: 100000 total elements, non-empty, every row exactly x.len(), integers <=2^53","items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"eta":{"type":"number","minimum":0,"default":0.01},"target":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"required":["W","x"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "grad".to_string(),
                description: "TTT gradient".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"W":{"type":"array","maxItems":100000,"description":"handler-enforced: 100000 total elements, non-empty, every row exactly x.len(), integers <=2^53","items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"eta":{"type":"number","minimum":0,"default":0.01},"target":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"required":["W","x"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One TTT weight update".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"W":{"type":"array","maxItems":100000,"description":"handler-enforced: 100000 total elements, non-empty, every row exactly x.len(), integers <=2^53","items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"eta":{"type":"number","minimum":0,"default":0.01},"target":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"required":["W","x"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "Update then project".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"W":{"type":"array","maxItems":100000,"description":"handler-enforced: 100000 total elements, non-empty, every row exactly x.len(), integers <=2^53","items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"eta":{"type":"number","minimum":0,"default":0.01},"target":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"required":["W","x"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sequence".to_string(),
                description: "TTT over a sequence, explicit W0".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"x_seq":{"type":"array","minItems":1,"maxItems":100000,"description":"handler-enforced: steps x W0 elements <= 10000000 work budget, integers <=2^53","items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"W0":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"eta":{"type":"number","minimum":0,"default":0.01}},"required":["x_seq","W0"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "init".to_string(),
                description: "numpy RNG init (rejected)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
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
