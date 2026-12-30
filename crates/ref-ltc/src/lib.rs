//! ref-ltc (codon `lc`) — exact port of
//! remote-migrations/diogenes/ALGOS/ltc.py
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
use sha2::{Digest, Sha256};
const MAX_FEATURE_DIM: i64 = 1024;
const MAX_HIDDEN_SIZE: i64 = 512;
const MAX_DELTA_T: f64 = 1.0;
const MAX_SUB_STEPS: i64 = 512;
const MAX_SUB_DT: f64 = 0.2;
fn sigmoid_clip(v: f64) -> f64 {
    1.0 / (1.0 + (-v.clamp(-30.0, 30.0)).exp())
}
struct Cell {
    wx_f: Vec<Vec<f64>>,
    wi_f: Vec<Vec<f64>>,
    b_f: Vec<f64>,
    wx_tau: Vec<Vec<f64>>,
    wi_tau: Vec<Vec<f64>>,
    b_tau: Vec<f64>,
    tau_base: f64,
    epsilon: f64,
    attractor: Vec<f64>,
}
fn cell_of(input: &Value) -> Result<Cell, OrganelleError> {
    let w = &input["weights"];
    check_fields(
        w,
        &[
            "Wx_f",
            "WI_f",
            "b_f",
            "Wx_tau",
            "WI_tau",
            "b_tau",
            "tau_base",
            "epsilon",
            "attractor",
            "A",
        ],
    )?;
    if w.get("A").is_some() && w.get("attractor").is_some() {
        return Err(err("weights A and attractor are mutually exclusive"));
    }
    let hidden = w["b_f"].as_array().map_or(0, |a| a.len()) as i64;
    let inp = w["WI_f"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|r| r.as_array())
        .map_or(0, |a| a.len()) as i64;
    if inp <= 0 {
        return Err(err("input_size must be > 0"));
    }
    if hidden <= 0 {
        return Err(err("hidden_size must be > 0"));
    }
    if inp > MAX_FEATURE_DIM {
        return Err(err(format!("input_size exceeds cap of {MAX_FEATURE_DIM}")));
    }
    if hidden > MAX_HIDDEN_SIZE {
        return Err(err(format!("hidden_size exceeds cap of {MAX_HIDDEN_SIZE}")));
    }
    let attractor = if w.get("A").is_some() {
        f64_list(&w["A"])?
    } else {
        vec![num_or(w, "attractor", 1.0)?; hidden as usize]
    };
    let cell = Cell {
        wx_f: matrix(&w["Wx_f"])?,
        wi_f: matrix(&w["WI_f"])?,
        b_f: f64_list(&w["b_f"])?,
        wx_tau: matrix(&w["Wx_tau"])?,
        wi_tau: matrix(&w["WI_tau"])?,
        b_tau: f64_list(&w["b_tau"])?,
        tau_base: num_or(w, "tau_base", 1.0).and_then(|v| {
            if v > 0.0 {
                Ok(v)
            } else {
                Err(err("tau_base must be > 0"))
            }
        })?,
        epsilon: num_or(w, "epsilon", 0.01).and_then(|v| {
            if v > 0.0 {
                Ok(v)
            } else {
                Err(err("epsilon must be > 0"))
            }
        })?,
        attractor,
    };
    // Shape validation: malformed weights indexed out of bounds in cell_step.
    let (h, i) = (hidden as usize, inp as usize);
    let shape = |m: &[Vec<f64>], rows: usize, cols: usize| {
        m.len() == rows && m.iter().all(|r| r.len() == cols)
    };
    if !shape(&cell.wx_f, h, h)
        || !shape(&cell.wi_f, h, i)
        || !shape(&cell.wx_tau, h, h)
        || !shape(&cell.wi_tau, h, i)
        || cell.b_tau.len() != h
        || cell.attractor.len() != h
    {
        return Err(err("weights shape incompatible with hidden/input size"));
    }
    Ok(cell)
}
fn cell_step(
    cell: &Cell,
    mut x: Vec<f64>,
    inp: &[f64],
    dt0: f64,
    max_sub_dt0: f64,
) -> Result<Vec<f64>, OrganelleError> {
    if x.len() != cell.b_f.len() || inp.len() != cell.wi_f[0].len() {
        return Err(err("x/I size does not match cell hidden/input size"));
    }
    if dt0 <= 0.0 || !dt0.is_finite() {
        return Ok(x);
    }
    if !max_sub_dt0.is_finite() || max_sub_dt0 <= 0.0 {
        return Err(err("max_sub_dt must be a finite positive float"));
    }
    let dt = dt0.min(MAX_DELTA_T);
    let max_sub_dt = max_sub_dt0.min(MAX_SUB_DT);
    let n_steps = ((dt / max_sub_dt).ceil() as i64).clamp(1, MAX_SUB_STEPS);
    let sub_dt = dt / n_steps as f64;
    for _ in 0..n_steps {
        let tau_pre = matvec(&cell.wx_tau, &x);
        let tau_in = matvec(&cell.wi_tau, inp);
        let f_pre = matvec(&cell.wx_f, &x);
        let f_in = matvec(&cell.wi_f, inp);
        x = x
            .iter()
            .enumerate()
            .map(|(i, xi)| {
                let tau = cell.tau_base * sigmoid_clip(tau_pre[i] + tau_in[i] + cell.b_tau[i])
                    + cell.epsilon;
                let f_gate = sigmoid_clip(f_pre[i] + f_in[i] + cell.b_f[i]);
                xi + sub_dt * ((-xi + f_gate * (cell.attractor[i] - xi)) / tau)
            })
            .collect();
    }
    Ok(x)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "constants" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({
            "MAX_FEATURE_DIM": MAX_FEATURE_DIM,
            "MAX_HIDDEN_SIZE": MAX_HIDDEN_SIZE, "MAX_DELTA_T": MAX_DELTA_T,
            "MAX_SUB_STEPS": MAX_SUB_STEPS, "MAX_SUB_DT": MAX_SUB_DT}))
        }
        "step" => {
            check_fields(input, &["x", "I", "dt", "max_sub_dt", "weights"])?;
            let cell = cell_of(input)?;
            let x = cell_step(
                &cell,
                f64_list(&input["x"])?,
                &f64_list(&input["I"])?,
                num(input, "dt")?,
                num_or(input, "max_sub_dt", 0.1)?,
            )?;
            if x.iter().any(|v| !v.is_finite()) {
                return Err(err("step output not finite"));
            }
            Ok(serde_json::json!({"x": x.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "sequence" => {
            check_fields(input, &["sequence", "weights", "x0", "dt_scale"])?;
            let cell = cell_of(input)?;
            let dt_scale = num_or(input, "dt_scale", 1.0 / 3600.0)?;
            if dt_scale <= 0.0 {
                return Err(err("dt_scale must be > 0"));
            }
            let hidden = cell.b_f.len();
            let mut x = if input.get("x0").is_some() {
                f64_list(&input["x0"])?
            } else {
                vec![0.0; hidden]
            };
            let mut states = Vec::new();
            let mut prev_t: Option<f64> = None;
            let seq = input["sequence"]
                .as_array()
                .ok_or_else(|| err("sequence [[t, I],...] required"))?;
            if seq.len() > 100_000 {
                return Err(err("sequence exceeds 100000 items"));
            }
            for item in seq {
                let pair = item
                    .as_array()
                    .filter(|p| p.len() == 2)
                    .ok_or_else(|| err("sequence items [t, I] required"))?;
                let t = pair[0]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| err("t required (finite number)"))?;
                let inp = f64_list(&pair[1])?;
                if inp.len() != cell.wi_f[0].len() {
                    return Err(err(format!(
                        "feature vector size {} does not match cell input_size {}",
                        inp.len(),
                        cell.wi_f[0].len()
                    )));
                }
                let raw_dt = prev_t.map_or(0.0, |p| t - p);
                x = cell_step(&cell, x, &inp, raw_dt * dt_scale, 0.1)?;
                states.push(x.clone());
                prev_t = Some(t);
            }
            Ok(serde_json::json!({"x": x, "states": states}))
        }
        "feature_hash" => {
            check_fields(input, &["text", "dim", "seed"])?;
            let text = text_of(input, "text")?;
            if text.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            let dim = match input.get("dim") {
                None => 32,
                Some(v) => v.as_i64().ok_or_else(|| err("dim must be an integer"))?,
            };
            if dim < 0 {
                return Err(err("feature dimension must be non-negative"));
            }
            if dim > MAX_FEATURE_DIM {
                return Err(err(format!(
                    "feature dimension exceeds cap of {MAX_FEATURE_DIM}"
                )));
            }
            let seed = match input.get("seed") {
                None => "ltc-fh",
                Some(v) => v.as_str().ok_or_else(|| err("seed must be a string"))?,
            };
            let raw = Sha256::digest(format!("{seed}:{text}").as_bytes());
            let repeats = ((dim * 2) as f64 / raw.len() as f64).ceil() as usize;
            let padded: Vec<u8> = raw
                .iter()
                .cloned()
                .cycle()
                .take(repeats * raw.len())
                .take((dim * 2) as usize)
                .collect();
            let mut vec: Vec<f64> = (0..dim as usize)
                .map(|i| {
                    let v = i16::from_be_bytes([padded[2 * i], padded[2 * i + 1]]);
                    v as f64 / 32768.0
                })
                .collect();
            let n = norm(&vec);
            if n > 0.0 {
                for v in vec.iter_mut() {
                    *v /= n;
                }
            }
            Ok(serde_json::json!({"vector": vec}))
        }
        "evidence_intensity" => {
            check_fields(input, &["states"])?;
            let states = matrix(&input["states"])?;
            if states.len() > 100_000 {
                return Err(err("states exceed 100000 rows"));
            }
            if states.iter().map(|s| s.len()).sum::<usize>() > 1_000_000 {
                return Err(err("states exceed 1000000 elements"));
            }
            if !states.is_empty()
                && (states[0].is_empty() || states.iter().any(|s| s.len() != states[0].len()))
            {
                return Err(err("states must be non-empty equal-length rows"));
            }
            if states.is_empty() {
                return Ok(serde_json::json!({"final_norm": 0.0,
                    "mean_norm": 0.0, "drift": 0.0, "peak_norm": 0.0,
                    "peak_idx": -1}));
            }
            let norms: Vec<f64> = states.iter().map(|s| norm(s)).collect();
            if norms.iter().any(|v| !v.is_finite()) {
                return Err(err("state norm not finite"));
            }
            let peak_idx = norms
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap()
                .0;
            let mut drift = 0.0;
            if states.len() >= 2 {
                let (na, nb) = (norms[0], norms[norms.len() - 1]);
                if na > 0.0 && nb > 0.0 {
                    let cos =
                        (dot(&states[0], &states[states.len() - 1]) / (na * nb)).clamp(-1.0, 1.0);
                    drift = 1.0 - cos;
                }
            }
            let mean_norm = norms.iter().sum::<f64>() / norms.len() as f64;
            if !mean_norm.is_finite() || !drift.is_finite() {
                return Err(err("evidence intensity not finite"));
            }
            Ok(serde_json::json!({"final_norm": nz(norms[norms.len() - 1]),
                "mean_norm": nz(mean_norm),
                "drift": nz(drift), "peak_norm": nz(norms[peak_idx]),
                "peak_idx": peak_idx}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ltc".to_string(),
        codon: "lc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference LTC cell organelle (ALGOS ltc.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "step".to_string(),
                description: "LTCCell step, explicit weights".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x", "I", "dt", "weights"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sequence".to_string(),
                description: "LTCSequence run, explicit weights".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["sequence", "weights"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "feature_hash".to_string(),
                description: "SHA256 feature hash vector".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "evidence_intensity".to_string(),
                description: "State trajectory intensity".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["states"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "constants".to_string(),
                description: "Caps constants".to_string(),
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
