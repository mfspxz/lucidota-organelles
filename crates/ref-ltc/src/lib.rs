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

/// Wave151: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave151: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion (>2^53 rounds).
    if let Some(u) = v.as_u64() {
        return (u <= 9_007_199_254_740_992).then_some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        return (i.unsigned_abs() <= 9_007_199_254_740_992).then_some(i as f64);
    }
    v.as_f64()
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v)
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    let direct: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    if direct.is_finite() {
        return direct;
    }
    // Terms overflowed (inf + -inf = NaN) although the dot is finite:
    // rescale both sides by max magnitude. Genuine overflow stays
    // non-finite for callers to reject.
    let sa = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let sb = b.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if sa > 0.0 && sb > 0.0 && sa.is_finite() && sb.is_finite() {
        let s: f64 = a.iter().zip(b).map(|(x, y)| (x / sa) * (y / sb)).sum();
        s * sa * sb
    } else {
        direct
    }
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter().map(|row| scaled_dot(row, x)).collect()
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
    scaled_dot(a, b)
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    // Hypot-style scaling: sqrt(2)*1e308 is finite although the
    // sum of squares overflows.
    let scale = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if scale == 0.0 || !scale.is_finite() {
        return scale;
    }
    scale
        * a.iter()
            .map(|v| (v / scale) * (v / scale))
            .sum::<f64>()
            .sqrt()
}

fn invisible(c: char) -> bool {
    is_invisible(c)
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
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
    let w = field(input, "weights")?;
    check_fields_named(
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
        "weights",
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
    // Borrowed shape cap before converting any matrix in full.
    let shape_ok = |key: &str, rows: i64, cols: i64| -> bool {
        match w[key].as_array() {
            Some(a) => {
                a.len() as i64 == rows
                    && a.iter()
                        .all(|r| r.as_array().is_some_and(|r| r.len() as i64 == cols))
            }
            None => false,
        }
    };
    let vec_ok =
        |key: &str, len: i64| -> bool { w[key].as_array().is_some_and(|a| a.len() as i64 == len) };
    if !shape_ok("Wx_f", hidden, hidden)
        || !shape_ok("WI_f", hidden, inp)
        || !shape_ok("Wx_tau", hidden, hidden)
        || !shape_ok("WI_tau", hidden, inp)
        || !vec_ok("b_tau", hidden)
        || (w.get("A").is_some() && !vec_ok("A", hidden))
    {
        return Err(err("weights shape incompatible with hidden/input size"));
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
    // Combined preactivation: Wx*x and WI*I computed separately each
    // overflow to +/-inf although their sum is finite (inf + -inf = NaN).
    fn preact(wx: &[Vec<f64>], wi: &[Vec<f64>], b: &[f64], x: &[f64], inp: &[f64]) -> Vec<f64> {
        wx.iter()
            .zip(wi)
            .zip(b)
            .map(|((wxr, wir), &bi)| {
                let direct: f64 = wxr.iter().zip(x).map(|(a, v)| a * v).sum::<f64>()
                    + wir.iter().zip(inp).map(|(a, v)| a * v).sum::<f64>()
                    + bi;
                if direct.is_finite() {
                    return direct;
                }
                let sa = wxr.iter().chain(wir).fold(bi.abs(), |m, v| m.max(v.abs()));
                let sv = x.iter().chain(inp).fold(1.0f64, |m, v| m.max(v.abs()));
                if sa == 0.0 || !sa.is_finite() || !sv.is_finite() {
                    return direct;
                }
                let s: f64 = wxr
                    .iter()
                    .zip(x)
                    .map(|(a, v)| (a / sa) * (v / sv))
                    .sum::<f64>()
                    + wir
                        .iter()
                        .zip(inp)
                        .map(|(a, v)| (a / sa) * (v / sv))
                        .sum::<f64>()
                    + (bi / sa) / sv;
                s * sa * sv
            })
            .collect()
    }
    for _ in 0..n_steps {
        let tau_pre = preact(&cell.wx_tau, &cell.wi_tau, &cell.b_tau, &x, inp);
        let f_pre = preact(&cell.wx_f, &cell.wi_f, &cell.b_f, &x, inp);
        x = x
            .iter()
            .enumerate()
            .map(|(i, xi)| {
                let tau = cell.tau_base * sigmoid_clip(tau_pre[i]) + cell.epsilon;
                let f_gate = sigmoid_clip(f_pre[i]);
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
            // Optionals first: mistyped dt/max_sub_dt masked by weights.
            num(input, "dt")?;
            num_or(input, "max_sub_dt", 0.1)?;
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
            let dt_scale = num_or(input, "dt_scale", 1.0 / 3600.0)?;
            if dt_scale <= 0.0 {
                return Err(err("dt_scale must be > 0"));
            }
            let cell = cell_of(input)?;
            let hidden = cell.b_f.len();
            let mut x = if input.get("x0").is_some() {
                f64_list(&input["x0"])?
            } else {
                vec![0.0; hidden]
            };
            let mut states = Vec::new();
            let mut prev_t: Option<f64> = None;
            let seq = field(input, "sequence")?.as_array().ok_or_else(|| {
                err(format!(
                    "sequence must be an array, got {}",
                    shape(&input["sequence"])
                ))
            })?;
            if seq.len() > 100_000 {
                return Err(err("sequence exceeds 100000 items"));
            }
            // Work budget: items x hidden x (hidden+input) matvec
            // terms (sub-steps multiply further, capped separately).
            let work =
                (seq.len() as u128) * (hidden as u128) * ((hidden + cell.wi_f[0].len()) as u128);
            if work > 10_000_000 {
                return Err(err("sequence work exceeds 10000000"));
            }
            for item in seq {
                let pair = item
                    .as_array()
                    .filter(|p| p.len() == 2)
                    .ok_or_else(|| err("sequence items [t, I] required"))?;
                let t = exact(&pair[0])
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
                // Wave151: decreasing timestamps silently froze
                // the cell (dt<=0 no-op in cell_step).
                if prev_t.is_some_and(|p| t < p) {
                    return Err(err("sequence timestamps must be non-decreasing"));
                }
                let raw_dt = prev_t.map_or(0.0, |p| t - p);
                x = cell_step(&cell, x, &inp, raw_dt * dt_scale, 0.1)?;
                states.push(x.clone());
                prev_t = Some(t);
            }
            let nz_vec = |v: &[f64]| v.iter().map(|a| nz(*a)).collect::<Vec<_>>();
            Ok(serde_json::json!({"x": nz_vec(&x),
                "states": states.iter().map(|s| nz_vec(s)).collect::<Vec<_>>()}))
        }
        "feature_hash" => {
            check_fields(input, &["text", "dim", "seed"])?;
            let text = text_of(input, "text")?;
            if text.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            // Seed (identity) first and bounded: it was uncapped and
            // masked by an out-of-range dim.
            let seed = match input.get("seed") {
                None => "ltc-fh",
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| err(format!("seed must be a string, got {}", shape(v))))?;
                    if s.is_empty()
                        || s.trim() != s
                        || s.chars().count() > 4096
                        || s.chars().any(invisible)
                    {
                        return Err(err(
                            "seed must be non-blank unpadded <= 4096 chars, no bidi/invisible characters",
                        ));
                    }
                    s
                }
            };
            let dim = match input.get("dim") {
                None => 32,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("dim must be an integer, got {}", shape(v))))?,
            };
            if dim < 0 {
                return Err(err("feature dimension must be non-negative"));
            }
            if dim > MAX_FEATURE_DIM {
                return Err(err(format!(
                    "feature dimension exceeds cap of {MAX_FEATURE_DIM}"
                )));
            }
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
            // Borrowed shape caps before converting every element.
            let raw = field(input, "states")?.as_array().ok_or_else(|| {
                err(format!(
                    "states must be an array, got {}",
                    shape(&input["states"])
                ))
            })?;
            if raw.len() > 100_000 {
                return Err(err("states exceed 100000 rows"));
            }
            let mut elements = 0usize;
            for (ri, r) in raw.iter().enumerate() {
                let row = r.as_array().ok_or_else(|| {
                    err(format!("states[{ri}] must be an array, got {}", shape(r)))
                })?;
                for (ci, x) in row.iter().enumerate() {
                    if exact(x).is_none_or(|f| !f.is_finite()) {
                        return Err(err(format!(
                            "states[{ri}][{ci}] must be a finite number, got {}",
                            shape(x)
                        )));
                    }
                }
                elements += row.len();
                if elements > 1_000_000 {
                    return Err(err("states exceed 1000000 elements"));
                }
            }
            let states = matrix(&input["states"])?;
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
                    let cos = {
                        let denom = na * nb;
                        let raw = if denom.is_finite() && denom > 0.0 {
                            dot(&states[0], &states[states.len() - 1]) / denom
                        } else {
                            // na*nb overflowed: normalize each side first.
                            let a: Vec<f64> = states[0].iter().map(|v| v / na).collect();
                            let b: Vec<f64> =
                                states[states.len() - 1].iter().map(|v| v / nb).collect();
                            dot(&a, &b)
                        };
                        // Snap rounding at the poles (drift 2.0, not
                        // 1.9999999999999998, for opposite states).
                        let c = raw.clamp(-1.0, 1.0);
                        if c > 1.0 - 1e-12 {
                            1.0
                        } else if c < -1.0 + 1e-12 {
                            -1.0
                        } else {
                            c
                        }
                    };
                    drift = 1.0 - cos;
                }
            }
            // Scaled mean: sum of norms can overflow although the
            // mean is finite.
            let mean_norm = {
                let direct: f64 = norms.iter().sum();
                if direct.is_finite() {
                    direct / norms.len() as f64
                } else {
                    norms.iter().map(|v| v / norms.len() as f64).sum()
                }
            };
            if !mean_norm.is_finite() || !drift.is_finite() {
                return Err(err("evidence intensity not finite"));
            }
            Ok(serde_json::json!({"final_norm": nz(norms[norms.len() - 1]),
                "mean_norm": nz(mean_norm),
                "drift": nz(drift), "peak_norm": nz(norms[peak_idx]),
                "peak_idx": peak_idx}))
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
        name: "ltc".to_string(),
        codon: "lc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference LTC cell organelle (ALGOS ltc.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "step".to_string(),
                description: "LTCCell step, explicit weights; dim in [0, 1024]; seed non-blank unpadded <=4096 no invisible/control; sequence timestamps non-decreasing; hidden_size <= 512".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["x","I","dt","weights"],"properties":{"x":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":512},"I":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":1024},"dt":{"type":"number"},"max_sub_dt":{"type":"number","default":0.1},"weights":{"type":"object","additionalProperties":false,"required":["Wx_f","WI_f","b_f","Wx_tau","WI_tau","b_tau"],"properties":{"Wx_f":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"WI_f":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"b_f":{"type":"array","items":{"type":"number"}},"Wx_tau":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"WI_tau":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"b_tau":{"type":"array","items":{"type":"number"}},"tau_base":{"type":"number","default":1.0},"epsilon":{"type":"number","default":0.01},"attractor":{"type":"number","default":1.0},"A":{"type":"array","items":{"type":"number"}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sequence".to_string(),
                description: "LTCSequence run, explicit weights".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sequence","weights"],"properties":{"sequence":{"type":"array","items":{"type":"array"},"maxItems":100000},"weights":{"type":"object"},"x0":{"type":"array","items":{"type":"number"},"maxItems":512},"dt_scale":{"type":"number","default":1.0/3600.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "feature_hash".to_string(),
                description: "SHA256 feature hash vector".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"dim":{"type":"integer","minimum":0,"maximum":1024,"default":32},"seed":{"type":"string","minLength":1,"maxLength":4096,"default":"ltc-fh"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "evidence_intensity".to_string(),
                description: "State trajectory intensity".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["states"],"properties":{"states":{"type":"array","items":{"type":"array","items":{"type":"number"}},"maxItems":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "constants".to_string(),
                description: "Caps constants".to_string(),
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
