//! ref-periodicity (codon `cy`) — periodicity detection via inter-arrival
//! time-series histograms. Acquired wave2 lane3 cap298 from unmapped
//! `algo:open-sable-periodicity-detection` ("time-series histograms").
//! Exact deterministic statistics; no inference. Fail-closed on <3 points,
//! non-finite values, or a non-positive tolerance/bin width.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave133: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes;
/// truncation is now marked with U+2026.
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
/// Wave133: name the actual JSON shape; non-object inputs and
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
/// Wave133: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
use std::collections::BTreeMap;
fn nums(v: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))?;
    // Wave99: cap before conversion (detect/histogram cap at 1000000).
    if a.len() > 1_000_000 {
        return Err(err(format!("{key}: capped at 1000000")));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            // Integers beyond 2^53 round through f64; distinct values
            // looked identical. Reject (wave66, as fisher/ssim).
            if let Some(u) = x.as_u64() {
                if u > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            if let Some(i) = x.as_i64() {
                if i.unsigned_abs() > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{key}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
/// Wave99: scalar read with the exact-integer bound array elements
/// already had (integers beyond 2^53 rounded silently via as_f64).
fn scalar(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
}
/// Dominant period = modal inter-arrival diff (ties: smallest diff);
/// regularity = fraction of diffs within `tol` of it (relative if tol<1? no:
/// absolute, caller-owned — no hidden policy).
fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
pub fn detect(ts: &[f64], tol: f64) -> Result<Value, OrganelleError> {
    if ts.len() < 3 {
        return Err(err("detect: at least 3 timestamps required"));
    }
    if ts.len() > 1_000_000 {
        return Err(err("detect: timestamps capped at 1000000"));
    }
    if !ts.iter().all(|v| v.is_finite()) {
        return Err(err("detect: finite numbers only"));
    }
    if tol <= 0.0 || !tol.is_finite() {
        return Err(err("detect: tolerance must be positive finite"));
    }
    let mut s = ts.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let diffs: Vec<f64> = s.windows(2).map(|w| w[1] - w[0]).collect();
    // Finite timestamps can still overflow the range: inf diffs made
    // scaled stats NaN, serialising as null (wave66).
    if !diffs.iter().all(|d| d.is_finite()) {
        return Err(err("detect: timestamp range out of finite range"));
    }
    // histogram keyed by exact diff bits (deterministic; -0.0 impossible post-sort)
    let mut hist: BTreeMap<u64, (f64, usize)> = BTreeMap::new();
    for d in &diffs {
        let e = hist.entry(d.to_bits()).or_insert((*d, 0));
        e.1 += 1;
    }
    let (period, mode_count) = hist
        .values()
        .fold((f64::INFINITY, 0usize), |(bp, bc), (d, c)| {
            if *c > bc || (*c == bc && *d < bp) {
                (*d, *c)
            } else {
                (bp, bc)
            }
        });
    let within = diffs.iter().filter(|d| (*d - period).abs() <= tol).count();
    let regularity = within as f64 / diffs.len() as f64;
    let mut sd = diffs.clone();
    sd.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Scaled statistics: unscaled sums overflow for diffs near f64::MAX.
    let scale = sd[sd.len() - 1];
    let (mean, std) = if scale == 0.0 {
        (0.0, 0.0)
    } else {
        let ds: Vec<f64> = diffs.iter().map(|d| d / scale).collect();
        let ms = ds.iter().sum::<f64>() / ds.len() as f64;
        let vs = ds.iter().map(|d| (d - ms).powi(2)).sum::<f64>() / ds.len() as f64;
        (scale * ms, scale * vs.sqrt())
    };
    let median = if sd.len() % 2 == 1 {
        sd[sd.len() / 2]
    } else {
        let (a, b) = (sd[sd.len() / 2 - 1], sd[sd.len() / 2]);
        if (a + b).is_finite() {
            (a + b) / 2.0
        } else {
            a / 2.0 + b / 2.0
        }
    };
    let mut bins: Vec<_> = hist.values().collect();
    bins.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    Ok(
        serde_json::json!({"n":s.len(),"diffs":diffs.len(),"period":period,"mode_count":mode_count,
      "regularity":regularity,"periodic":regularity>=0.8 && period>0.0,
      "mean":mean,"median":median,"std":std,"min":sd[0],"max":sd[sd.len()-1],
      "histogram":bins.iter().map(|(d,c)|serde_json::json!({"diff":d,"count":c})).collect::<Vec<_>>()}),
    )
}
pub fn histogram(vals: &[f64], width: f64) -> Result<Value, OrganelleError> {
    if vals.is_empty() {
        return Err(err("histogram: values required"));
    }
    if vals.len() > 1_000_000 {
        return Err(err("histogram: values capped at 1000000"));
    }
    if !vals.iter().all(|v| v.is_finite()) {
        return Err(err("histogram: finite numbers only"));
    }
    if width <= 0.0 || !width.is_finite() {
        return Err(err("histogram: bin_width must be positive finite"));
    }
    let mut bins: BTreeMap<i64, usize> = BTreeMap::new();
    for v in vals {
        let r = v / width;
        // Saturating cast + k+1 overflowed (panic) for huge ratios.
        if !r.is_finite() || !(-9.0e18..=9.0e18).contains(&r) {
            return Err(err("histogram: bin index out of range"));
        }
        *bins.entry(r.floor() as i64).or_insert(0) += 1;
    }
    let mut out = Vec::new();
    for (k, c) in &bins {
        let (lo, hi) = (*k as f64 * width, (*k + 1) as f64 * width);
        if !lo.is_finite() || !hi.is_finite() {
            return Err(err("histogram: bin edge out of range"));
        }
        out.push(serde_json::json!({"lo":lo,"hi":hi,"count":c}));
    }
    Ok(serde_json::json!({"total":vals.len(),"bin_width":width,"bins":out}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "detect" => {
            check_keys(input, &["timestamps", "tolerance"])?;
            // Scalar parsed first (wave66): mistyped tolerance must not
            // be masked by timestamps shape errors.
            let tol = scalar(input, "tolerance")?;
            detect(&nums(field(input, "timestamps")?, "timestamps")?, tol)
        }
        "histogram" => {
            check_keys(input, &["values", "bin_width"])?;
            let width = scalar(input, "bin_width")?;
            histogram(&nums(field(input, "values")?, "values")?, width)
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "periodicity".to_string(), codon: "cy".to_string(),
        version: "1.0.0".to_string(), description: "Periodicity detection: inter-arrival histogram, dominant period, regularity (open-sable.periodicity-detection)".to_string(),
        contracts: vec![Contract { op: "detect".to_string(), description: "dominant period + regularity from timestamps".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["timestamps","tolerance"],"properties":{"timestamps":{"type":"array","items":{"type":"number","description":"finite; integers beyond 2^53 rejected (handler-enforced)"},"minItems":3,"maxItems":1000000},"tolerance":{"type":"number","minimum":0,"description":"must be > 0 (exclusive bound, handler-enforced); integers beyond 2^53 rejected"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "histogram".to_string(), description: "fixed-width value histogram".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values","bin_width"],"properties":{"values":{"type":"array","items":{"type":"number","description":"finite; integers beyond 2^53 rejected (handler-enforced)"},"minItems":1,"maxItems":1000000},"bin_width":{"type":"number","minimum":0,"description":"must be > 0 (exclusive bound, handler-enforced); integers beyond 2^53 rejected"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.into(), chain: true },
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn exact_period() {
        let o = detect(&[0., 60., 120., 180., 240.], 0.001).unwrap();
        assert_eq!(o["period"], 60.0);
        assert_eq!(o["regularity"], 1.0);
        assert_eq!(o["periodic"], true);
        assert_eq!(o["std"], 0.0);
    }
    #[test]
    fn jitter_within_tolerance() {
        let o = detect(&[0., 61., 120., 181., 241.], 2.0).unwrap();
        assert_eq!(o["periodic"], true);
        assert!(o["regularity"].as_f64().unwrap() >= 0.8);
    }
    #[test]
    fn irregular_rejected_as_periodic() {
        let o = detect(&[0., 1., 50., 51., 500.], 0.5).unwrap();
        assert_eq!(o["periodic"], false);
    }
    #[test]
    fn unsorted_input_sorted() {
        assert_eq!(detect(&[120., 0., 60.], 0.001).unwrap()["period"], 60.0);
    }
    #[test]
    fn histogram_bins() {
        let o = histogram(&[0.5, 1.5, 1.9, 7.0], 2.0).unwrap();
        assert_eq!(o["bins"][0]["count"], 3);
        assert_eq!(o["bins"][1]["lo"], 6.0);
    }
    #[test]
    fn fail_closed() {
        assert!(detect(&[1., 2.], 1.).is_err());
        assert!(detect(&[0., 1., 2.], 0.).is_err());
        assert!(histogram(&[], 1.).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
