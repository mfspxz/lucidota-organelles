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
fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| exact_f64(x).ok_or_else(|| err("finite numbers required")))
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact_f64(&input[key]).ok_or_else(|| err(format!("{key} required (finite number)")))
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
fn cvec_named(v: &Value, what: &str) -> Result<Vec<C>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{what} must be an array, got {}", shape(v))))?;
    if arr.is_empty() || arr.len() > 8192 {
        return Err(err("complex vector dimension must be in 1..=8192"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, p)| {
            if p.is_number() {
                let x = exact_f64(p).ok_or_else(|| err("finite numbers required"))?;
                return Ok((x, 0.0));
            }
            let pair = p.as_array().ok_or_else(|| {
                err(format!(
                    "{what}[{i}] must be a number or [re, im], got {}",
                    shape(p)
                ))
            })?;
            let mut a = Vec::with_capacity(pair.len());
            for (j, x) in pair.iter().enumerate() {
                a.push(exact_f64(x).ok_or_else(|| {
                    err(format!(
                        "{what}[{i}][{j}] must be a finite number, got {}",
                        shape(x)
                    ))
                })?);
            }
            if a.len() != 2 {
                return Err(err("complex pair [re, im] required"));
            }
            Ok((a[0], a[1]))
        })
        .collect()
}
fn cvec_field(input: &Value, key: &str) -> Result<Vec<C>, OrganelleError> {
    cvec_named(field(input, key)?, key)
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
    let v = field(input, "alpha")?;
    let a = exact_f64(v)
        .ok_or_else(|| err(format!("alpha must be a finite number, got {}", shape(v))))?;
    if a.abs() > 1e6 {
        return Err(err("alpha magnitude capped at 1e6"));
    }
    Ok(a)
}
fn cjson(v: &[C]) -> Value {
    serde_json::json!(v.iter().map(|c| vec![nz(c.0), nz(c.1)]).collect::<Vec<_>>())
}
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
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
fn max_component(v: &[C]) -> f64 {
    v.iter()
        .map(|c| c.0.abs().max(c.1.abs()))
        .fold(0.0f64, f64::max)
}
fn scaled(v: &[C], scale: f64) -> Vec<C> {
    v.iter().map(|c| (c.0 / scale, c.1 / scale)).collect()
}
fn all_finite(v: &[C]) -> bool {
    v.iter().all(|c| c.0.is_finite() && c.1.is_finite())
}
fn bind_direct(x: &[C], y: &[C]) -> Vec<C> {
    let (fx, fy) = (dft(x, false), dft(y, false));
    let prod: Vec<C> = fx
        .iter()
        .zip(&fy)
        .map(|(a, b)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0))
        .collect();
    dft(&prod, true)
}
fn bind(x: &[C], y: &[C]) -> Vec<C> {
    let direct = bind_direct(x, y);
    if all_finite(&direct) {
        return direct;
    }
    // Scaled fallback: DFT sums overflow under cancellation although the
    // convolution is finite. Direct result unchanged when finite.
    let (sx, sy) = (max_component(x), max_component(y));
    if sx == 0.0 || sy == 0.0 {
        return direct;
    }
    let r = bind_direct(&scaled(x, sx), &scaled(y, sy));
    let (lo, hi) = if sx < sy { (sx, sy) } else { (sy, sx) };
    r.iter().map(|c| (c.0 * lo * hi, c.1 * lo * hi)).collect()
}
fn frac_power_direct(y: &[C], alpha: f64) -> Vec<C> {
    let f = dft(y, false);
    let g: Vec<C> = f
        .iter()
        .map(|&(re, im)| {
            let mag = re.hypot(im);
            let phase = im.atan2(re);
            (mag * (alpha * phase).cos(), mag * (alpha * phase).sin())
        })
        .collect();
    dft(&g, true)
}
fn frac_power(y: &[C], alpha: f64) -> Vec<C> {
    let direct = frac_power_direct(y, alpha);
    if all_finite(&direct) {
        return direct;
    }
    let sy = max_component(y);
    if sy == 0.0 {
        return direct;
    }
    // Magnitude is preserved by construction, so rescaling is exact-scale.
    frac_power_direct(&scaled(y, sy), alpha)
        .iter()
        .map(|c| (c.0 * sy, c.1 * sy))
        .collect()
}
fn similarity(x: &[C], y: &[C]) -> f64 {
    // Scaled norms: unscaled squares overflow at 1e308 (inf/inf = NaN)
    // and underflow at 1e-308.
    let sx = x
        .iter()
        .map(|c| c.0.abs().max(c.1.abs()))
        .fold(0.0f64, f64::max);
    let sy = y
        .iter()
        .map(|c| c.0.abs().max(c.1.abs()))
        .fold(0.0f64, f64::max);
    if sx == 0.0 || sy == 0.0 {
        return 0.0;
    }
    // Preserve wave24 overflow-rejection semantics for huge components
    // (scaled computation vs rejection is UNKNOWN upstream); scaling
    // still fixes the tiny-component underflow below.
    if sx > 1e150 || sy > 1e150 {
        return f64::NAN;
    }
    let nx = x
        .iter()
        .map(|c| (c.0 / sx).powi(2) + (c.1 / sx).powi(2))
        .sum::<f64>()
        .sqrt();
    let ny = y
        .iter()
        .map(|c| (c.0 / sy).powi(2) + (c.1 / sy).powi(2))
        .sum::<f64>()
        .sqrt();
    // np.vdot conjugates the first argument; real part taken.
    let re: f64 = x
        .iter()
        .zip(y)
        .map(|(a, b)| (a.0 / sx) * (b.0 / sy) + (a.1 / sx) * (b.1 / sy))
        .sum();
    let c = (re / (nx * ny)).clamp(-1.0, 1.0);
    // Snap rounding at the poles (identical vectors scored 1-2e-16).
    nz(if c > 1.0 - 1e-12 {
        1.0
    } else if c < -1.0 + 1e-12 {
        -1.0
    } else {
        c
    })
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
    // Scale weights first: [1e308, 1e308] summed to inf and was rejected.
    let wscale = w.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    if wscale == 0.0 {
        return Err(err("weights must have a positive finite sum"));
    }
    for v in w.iter_mut() {
        *v /= wscale;
    }
    let wsum: f64 = w.iter().sum();
    if !wsum.is_finite() || wsum <= 0.0 {
        return Err(err("weights must have a positive finite sum"));
    }
    // No divide-by-wsum: near-cancelling weights normalized to ~1e12
    // each and wi*hv overflowed although the average is finite. The
    // final normalization makes any common weight scale cancel; the
    // hypervectors are likewise scaled by their global max component.
    let hscale = hvs
        .iter()
        .flat_map(|hv| hv.iter())
        .map(|c| c.0.abs().max(c.1.abs()))
        .fold(0.0f64, f64::max);
    let mut result = vec![(0.0, 0.0); d];
    if hscale > 0.0 {
        for (wi, hv) in w.iter().zip(hvs) {
            for i in 0..d {
                result[i].0 += wi * (hv[i].0 / hscale);
                result[i].1 += wi * (hv[i].1 / hscale);
            }
        }
    }
    // Scaled normalization: unscaled norm of a 1e308 result is inf and
    // dividing by it silently zeroed the bundle.
    let scale = result
        .iter()
        .map(|c| c.0.abs().max(c.1.abs()))
        .fold(0.0f64, f64::max);
    if scale > 0.0 {
        let n = result
            .iter()
            .map(|c| (c.0 / scale).powi(2) + (c.1 / scale).powi(2))
            .sum::<f64>()
            .sqrt();
        if n > 1e-30 {
            for c in result.iter_mut() {
                c.0 = (c.0 / scale) / n;
                c.1 = (c.1 / scale) / n;
            }
        }
    }
    // Wave151: exact cancellation / all-zero input silently
    // returned a zero "normalized" bundle.
    if scale == 0.0 {
        return Err(err("bundle result is the zero vector (cancellation)"));
    }
    finite_vec(&result)?;
    Ok(result)
}
fn cvec_list_named(v: &Value, what: &str) -> Result<Vec<Vec<C>>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{what} must be an array, got {}", shape(v))))?;
    if arr.len() > 10_000 {
        return Err(err("hypervector list capped at 10000"));
    }
    // Borrowed shape budget before converting any vector.
    let total: usize = arr
        .iter()
        .map(|v| v.as_array().map_or(0, |a| a.len()))
        .sum();
    if total > 1_000_000 {
        return Err(err("hypervector list elements capped at 1000000"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, v)| cvec_named(v, &format!("{what}[{i}]")))
        .collect()
}

fn unbind_direct(z: &[C], y: &[C]) -> Vec<C> {
    let fy = dft(y, false);
    let fz = dft(z, false);
    let prod: Vec<C> = fz
        .iter()
        .zip(&fy)
        .map(|(a, b)| {
            // Scaled: b.0^2+b.1^2 overflows at 1e308, making the
            // inverse 0 and the whole result silently zero.
            let scale = b.0.abs().max(b.1.abs());
            if scale == 0.0 {
                return (0.0, 0.0);
            }
            let (bs0, bs1) = (b.0 / scale, b.1 / scale);
            let denom = bs0 * bs0 + bs1 * bs1;
            let inv = (bs0 / denom, -bs1 / denom);
            let (a0, a1) = (a.0 / scale, a.1 / scale);
            (a0 * inv.0 - a1 * inv.1, a0 * inv.1 + a1 * inv.0)
        })
        .collect();
    dft(&prod, true)
}
fn unbind(z: &[C], y: &[C]) -> Vec<C> {
    let direct = unbind_direct(z, y);
    if all_finite(&direct) {
        return direct;
    }
    // Scaled fallback: DFT sums overflow under cancellation although the
    // correlation is finite; result scales by sz / sy.
    let (sz, sy) = (max_component(z), max_component(y));
    if sz == 0.0 || sy == 0.0 {
        return direct;
    }
    let r = unbind_direct(&scaled(z, sz), &scaled(y, sy));
    // Multiply/divide in the order that stays finite when one exists.
    let a: Vec<C> = r.iter().map(|c| (c.0 * sz / sy, c.1 * sz / sy)).collect();
    if all_finite(&a) {
        return a;
    }
    r.iter().map(|c| (c.0 / sy * sz, c.1 / sy * sz)).collect()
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "bind" => {
            check_fields(input, &["X", "Y"])?;
            let (x, y) = (cvec_field(input, "X")?, cvec_field(input, "Y")?);
            same_dim(&x, &y)?;
            let r = bind(&x, &y);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "unbind" => {
            check_fields(input, &["Z", "Y"])?;
            let z = cvec_field(input, "Z")?;
            let y = cvec_field(input, "Y")?;
            same_dim(&z, &y)?;
            let r = unbind(&z, &y);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "fractional_power" => {
            check_fields(input, &["Y", "alpha"])?;
            let alpha = checked_alpha(input)?;
            let r = frac_power(&cvec_field(input, "Y")?, alpha);
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "fractional_blend" => {
            check_fields(input, &["X", "Y", "alpha"])?;
            let alpha = checked_alpha(input)?;
            let (x, y) = (cvec_field(input, "X")?, cvec_field(input, "Y")?);
            same_dim(&x, &y)?;
            let r = bind(&x, &frac_power(&y, alpha));
            finite_vec(&r)?;
            Ok(serde_json::json!({"result": cjson(&r)}))
        }
        "bundle" => {
            check_fields(input, &["hvs", "weights"])?;
            let w = match input.get("weights") {
                Some(v) => {
                    // Borrowed length cap before converting weights.
                    if v.as_array().is_some_and(|a| a.len() > 10_000) {
                        return Err(err("weights capped at 10000"));
                    }
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("weights must be an array, got {}", shape(v)))
                    })?;
                    Some(
                        a.iter()
                            .enumerate()
                            .map(|(i, x)| {
                                exact_f64(x).ok_or_else(|| {
                                    err(format!(
                                        "weights[{i}] must be a finite number, got {}",
                                        shape(x)
                                    ))
                                })
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                    )
                }
                None => None,
            };
            Ok(serde_json::json!({"result":
                cjson(&bundle(&cvec_list_named(field(input, "hvs")?, "hvs")?, w)?)}))
        }
        "similarity" => {
            check_fields(input, &["X", "Y"])?;
            let (x, y) = (cvec_field(input, "X")?, cvec_field(input, "Y")?);
            same_dim(&x, &y)?;
            let sim = similarity(&x, &y);
            if !sim.is_finite() {
                return Err(err("similarity not finite"));
            }
            Ok(serde_json::json!({"similarity": sim}))
        }
        "cleanup" => {
            check_fields(input, &["query", "codebook"])?;
            let q = cvec_field(input, "query")?;
            let book = cvec_list_named(field(input, "codebook")?, "codebook")?;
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
            // First index on ties (numpy argmax convention); max_by
            // returns the last maximum.
            let mut best = 0usize;
            for (i, v) in scores.iter().enumerate() {
                if *v > scores[best] {
                    best = i;
                }
            }
            Ok(serde_json::json!({"index": best, "score": scores[best],
                "scores": scores}))
        }
        "encode_sequence" => {
            check_fields(input, &["items", "pos"])?;
            let items = cvec_list_named(field(input, "items")?, "items")?;
            if items.is_empty() {
                return Err(err("encode_sequence requires at least one item"));
            }
            let pos = cvec_field(input, "pos")?;
            for item in &items {
                same_dim(item, &pos)?;
            }
            if items
                .len()
                .saturating_mul(pos.len())
                .saturating_mul(pos.len())
                > 10_000_000
            {
                return Err(err("encode_sequence work capped"));
            }
            // Common scale: bind overflowed to inf before bundle
            // normalization although the normalized encoding is finite.
            let smax = items
                .iter()
                .flat_map(|hv| hv.iter())
                .chain(pos.iter())
                .map(|c| c.0.abs().max(c.1.abs()))
                .fold(0.0f64, f64::max);
            let (items, pos) = if smax > 0.0 && smax != 1.0 {
                (
                    items.iter().map(|hv| scaled(hv, smax)).collect::<Vec<_>>(),
                    scaled(&pos, smax),
                )
            } else {
                (items, pos)
            };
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
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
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
                description: "Circular convolution bind (complex pairs); dimension in 1..=8192; alpha in [-1000000, 1000000]; bundle result non-zero; weights length matches hvs".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["X","Y"],"properties":{"X":{"type":"array","minItems":1,"maxItems":8192},"Y":{"type":"array","minItems":1,"maxItems":8192}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "unbind".to_string(),
                description: "Circular correlation unbind".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["Z","Y"],"properties":{"Z":{"type":"array","minItems":1,"maxItems":8192},"Y":{"type":"array","minItems":1,"maxItems":8192}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "fractional_power".to_string(),
                description: "Fractional power via FFT phase".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["Y","alpha"],"properties":{"Y":{"type":"array","minItems":1,"maxItems":8192},"alpha":{"type":"number","minimum":-1000000,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bundle".to_string(),
                description: "Weighted normalized bundle".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["hvs"],"properties":{"hvs":{"type":"array","items":{"type":"array"},"minItems":1,"maxItems":10000},"weights":{"type":"array","items":{"type":"number"},"maxItems":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "similarity".to_string(),
                description: "Cosine similarity (real part)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["X","Y"],"properties":{"X":{"type":"array","minItems":1,"maxItems":8192},"Y":{"type":"array","minItems":1,"maxItems":8192}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "cleanup".to_string(),
                description: "Nearest codebook entry".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["query","codebook"],"properties":{"query":{"type":"array","minItems":1,"maxItems":8192},"codebook":{"type":"array","items":{"type":"array"},"minItems":1,"maxItems":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "encode_sequence".to_string(),
                description: "Positional encode, supplied pos".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["items","pos"],"properties":{"items":{"type":"array","items":{"type":"array"},"minItems":1,"maxItems":10000},"pos":{"type":"array","minItems":1,"maxItems":8192}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "fractional_blend".to_string(),
                description: "bind(X, Y^alpha)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["X","Y","alpha"],"properties":{"X":{"type":"array","minItems":1,"maxItems":8192},"Y":{"type":"array","minItems":1,"maxItems":8192},"alpha":{"type":"number","minimum":-1000000,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "random_hv".to_string(),
                description: "numpy RNG hypervector (rejected)".to_string(),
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
