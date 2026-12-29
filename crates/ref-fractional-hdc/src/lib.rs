//! ref-fractional-hdc (codon `fh`) — exact port of
//! remote-migrations/diogenes/ALGOS/fractional_hdc.py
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

// Complex vectors as [re, im] pairs; naive DFT (exact definition of the
// numpy FFT used by the source; parity tolerance covers summation order).
type C = (f64, f64);
fn cvec(v: &Value) -> Result<Vec<C>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err("complex vector [[re,im],...] required"))?;
    if arr.is_empty() || arr.len() > 8192 {
        return Err(err("complex vector dimension must be in 1..=8192"));
    }
    arr.iter()
        .map(|p| {
            if let Some(x) = p.as_f64() {
                if !x.is_finite() {
                    return Err(err("finite numbers required"));
                }
                return Ok((x, 0.0));
            }
            let a = f64_list(p)?;
            if a.len() != 2 {
                return Err(err("complex pair [re, im] required"));
            }
            Ok((a[0], a[1]))
        })
        .collect()
}
fn same_dim(a: &[C], b: &[C]) -> Result<(), OrganelleError> {
    if a.len() != b.len() {
        return Err(err("hypervector dimensions must match"));
    }
    Ok(())
}
fn finite_vec(v: &[C]) -> Result<(), OrganelleError> {
    if v.iter().any(|c| !c.0.is_finite() || !c.1.is_finite()) {
        return Err(err("result not finite"));
    }
    Ok(())
}
fn checked_alpha(input: &Value) -> Result<f64, OrganelleError> {
    let a = num(input, "alpha")?;
    if a.abs() > 1e6 {
        return Err(err("alpha magnitude capped at 1e6"));
    }
    Ok(a)
}
fn cjson(v: &[C]) -> Value {
    serde_json::json!(v.iter().map(|c| vec![c.0, c.1]).collect::<Vec<_>>())
}
fn dft(x: &[C], inverse: bool) -> Vec<C> {
    let n = x.len();
    (0..n)
        .map(|k| {
            let (mut re, mut im) = (0.0, 0.0);
            for (j, &(xr, xi)) in x.iter().enumerate() {
                let ang =
                    (if inverse { 2.0 } else { -2.0 }) * std::f64::consts::PI * (j * k) as f64
                        / n as f64;
                let (c, s) = (ang.cos(), ang.sin());
                re += xr * c - xi * s;
                im += xr * s + xi * c;
            }
            if inverse {
                (re / n as f64, im / n as f64)
            } else {
                (re, im)
            }
        })
        .collect()
}
fn bind(x: &[C], y: &[C]) -> Vec<C> {
    let (fx, fy) = (dft(x, false), dft(y, false));
    let prod: Vec<C> = fx
        .iter()
        .zip(&fy)
        .map(|(a, b)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0))
        .collect();
    dft(&prod, true)
}
fn frac_power(y: &[C], alpha: f64) -> Vec<C> {
    let f = dft(y, false);
    let g: Vec<C> = f
        .iter()
        .map(|&(re, im)| {
            let mag = (re * re + im * im).sqrt();
            let phase = im.atan2(re);
            (mag * (alpha * phase).cos(), mag * (alpha * phase).sin())
        })
        .collect();
    dft(&g, true)
}
fn similarity(x: &[C], y: &[C]) -> f64 {
    let nx = x.iter().map(|c| c.0 * c.0 + c.1 * c.1).sum::<f64>().sqrt();
    let ny = y.iter().map(|c| c.0 * c.0 + c.1 * c.1).sum::<f64>().sqrt();
    if nx < 1e-30 || ny < 1e-30 {
        return 0.0;
    }
    // np.vdot conjugates the first argument; real part taken.
    let re: f64 = x.iter().zip(y).map(|(a, b)| a.0 * b.0 + a.1 * b.1).sum();
    re / (nx * ny)
}
fn bundle(hvs: &[Vec<C>], weights: Option<Vec<f64>>) -> Result<Vec<C>, OrganelleError> {
    if hvs.is_empty() {
        return Err(err("bundle requires at least one hypervector"));
    }
    let d = hvs[0].len();
    if hvs.iter().any(|v| v.len() != d) {
        return Err(err("all hypervectors must have equal dimension"));
    }
    let mut w = weights.unwrap_or_else(|| vec![1.0; hvs.len()]);
    if w.len() != hvs.len() {
        return Err(err("weights length must match hypervector count"));
    }
    let wsum: f64 = w.iter().sum();
    if !wsum.is_finite() || wsum <= 0.0 {
        return Err(err("weights must have a positive finite sum"));
    }
    let s: f64 = wsum + 1e-30;
    for v in w.iter_mut() {
        *v /= s;
    }
    let mut result = vec![(0.0, 0.0); d];
    for (wi, hv) in w.iter().zip(hvs) {
        for i in 0..d {
            result[i].0 += wi * hv[i].0;
            result[i].1 += wi * hv[i].1;
        }
    }
    let n = result
        .iter()
        .map(|c| c.0 * c.0 + c.1 * c.1)
        .sum::<f64>()
        .sqrt();
    if n > 1e-30 {
        for c in result.iter_mut() {
            c.0 /= n;
            c.1 /= n;
        }
    }
    finite_vec(&result)?;
    Ok(result)
}
fn cvec_list(v: &Value) -> Result<Vec<Vec<C>>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err("array of complex vectors required"))?;
    if arr.len() > 10_000 {
        return Err(err("hypervector list capped at 10000"));
    }
    arr.iter().map(cvec).collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bind" => {
            let (x, y) = (cvec(&input["X"])?, cvec(&input["Y"])?);
            same_dim(&x, &y)?;
            let r = bind(&x, &y);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "unbind" => {
            let z = cvec(&input["Z"])?;
            let y = cvec(&input["Y"])?;
            same_dim(&z, &y)?;
            let fy = dft(&y, false);
            let fz = dft(&z, false);
            let prod: Vec<C> = fz
                .iter()
                .zip(&fy)
                .map(|(a, b)| {
                    let denom = b.0 * b.0 + b.1 * b.1 + 1e-30;
                    let inv = (b.0 / denom, -b.1 / denom);
                    (a.0 * inv.0 - a.1 * inv.1, a.0 * inv.1 + a.1 * inv.0)
                })
                .collect();
            let r = dft(&prod, true);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "fractional_power" => {
            let r = frac_power(&cvec(&input["Y"])?, checked_alpha(input)?);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "fractional_blend" => {
            let (x, y) = (cvec(&input["X"])?, cvec(&input["Y"])?);
            same_dim(&x, &y)?;
            let r = bind(&x, &frac_power(&y, checked_alpha(input)?));
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "bundle" => {
            let w = if input.get("weights").is_some() {
                Some(f64_list(&input["weights"])?)
            } else {
                None
            };
            Ok(serde_json::json!({"result":
                cjson(&bundle(&cvec_list(&input["hvs"])?, w)?)}))
        }
        "similarity" => {
            let (x, y) = (cvec(&input["X"])?, cvec(&input["Y"])?);
            same_dim(&x, &y)?;
            let sim = similarity(&x, &y);
            if !sim.is_finite() {
                return Err(err("similarity not finite"));
            }
            Ok(serde_json::json!({"similarity": sim}))
        }
        "cleanup" => {
            let q = cvec(&input["query"])?;
            let book = cvec_list(&input["codebook"])?;
            if book.is_empty() {
                return Err(err("codebook must not be empty"));
            }
            for hv in &book {
                same_dim(&q, hv)?;
            }
            let scores: Vec<f64> = book.iter().map(|hv| similarity(&q, hv)).collect();
            if scores.iter().any(|v| !v.is_finite()) {
                return Err(err("cleanup scores not finite"));
            }
            let best = scores
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap()
                .0;
            Ok(serde_json::json!({"index": best, "score": scores[best],
                "scores": scores}))
        }
        "encode_sequence" => {
            let items = cvec_list(&input["items"])?;
            if items.is_empty() {
                return Err(err("encode_sequence requires at least one item"));
            }
            let pos = cvec(&input["pos"])?;
            for item in &items {
                same_dim(item, &pos)?;
            }
            let bound: Vec<Vec<C>> = items
                .iter()
                .enumerate()
                .map(|(i, item)| bind(item, &frac_power(&pos, i as f64)))
                .collect();
            Ok(serde_json::json!({"result": cjson(&bundle(&bound, None)?)}))
        }
        "random_hv" => Err(err(
            "numpy default_rng hypervector not ported; supply explicit vectors/pos",
        )),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "fractional-hdc".to_string(),
        codon: "fh".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference fractional HDC organelle (ALGOS fractional_hdc.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "bind".to_string(),
                description: "Circular convolution bind (complex pairs)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["X", "Y"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "unbind".to_string(),
                description: "Circular correlation unbind".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["Z", "Y"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "fractional_power".to_string(),
                description: "Fractional power via FFT phase".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["Y", "alpha"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "bundle".to_string(),
                description: "Weighted normalized bundle".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["hvs"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "similarity".to_string(),
                description: "Cosine similarity (real part)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["X", "Y"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "cleanup".to_string(),
                description: "Nearest codebook entry".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["query", "codebook"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "encode_sequence".to_string(),
                description: "Positional encode, supplied pos".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["items", "pos"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "fractional_blend".to_string(),
                description: "bind(X, Y^alpha)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["X", "Y", "alpha"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "random_hv".to_string(),
                description: "numpy RNG hypervector (rejected)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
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
