//! ref-cusum (codon `cu`) — inventory A30 CUSUM. Ported from
//! pattern-analysis-10x/waves/w3/crates/temporal/src/cusum.rs:24-118 plus
//! median/robust_sigma from series.rs:88-126 (A34 helpers). Logic unchanged.
//! ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave156: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave156: name the actual JSON shape; missing vs null vs mistyped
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

pub fn median(v: Vec<f64>) -> f64 {
    // Wave121: non-finite samples poisoned the sort (Equal fallback)
    // and -0.0 stayed negative; filter like cusum() does, canonicalize.
    let mut v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    let m = if n % 2 == 1 {
        v[n / 2]
    } else {
        // a/2 + b/2: (a + b) / 2 overflows to inf for huge same-sign pairs
        v[n / 2 - 1] / 2.0 + v[n / 2] / 2.0
    };
    if m == 0.0 {
        0.0
    } else {
        m
    }
}
pub fn robust_sigma(y: &[f64]) -> f64 {
    if y.len() < 2 || y.iter().any(|v| !v.is_finite()) {
        return 1.0;
    }
    // Scale-invariant (wave87): compute on y/max_abs so diffs cannot
    // overflow, and thresholds below are relative to the deviation
    // scale, not an absolute 1e-12 that swallowed tiny series whole.
    let max_abs = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if max_abs == 0.0 {
        return 1.0;
    }
    // Ordinary magnitudes unscaled (exact pinned values preserved);
    // extreme magnitudes scaled so diffs cannot overflow/underflow.
    if max_abs > 1e100 || max_abs < 1e-100 {
        let scaled: Vec<f64> = y.iter().map(|v| v / max_abs).collect();
        match robust_sigma_scaled(&scaled) {
            // Saturate: a genuine sigma beyond f64::MAX stays finite.
            Some(s) => (s * max_abs).min(f64::MAX),
            None => 1.0,
        }
    } else {
        // Pinned fallback: constant series sigma is exactly 1.0.
        robust_sigma_scaled(y).unwrap_or(1.0)
    }
}
fn robust_sigma_scaled(y: &[f64]) -> Option<f64> {
    let diffs: Vec<f64> = y.windows(2).map(|w| w[1] - w[0]).collect();
    let med = median(diffs.clone());
    let dev: Vec<f64> = diffs.iter().map(|d| (d - med).abs()).collect();
    // Threshold scale includes diff magnitude: floating-noise
    // deviations (~1e-17 on unit diffs) must fall through, not win.
    let dev_scale = dev
        .iter()
        .fold(0.0f64, |m, v| m.max(*v))
        .max(diffs.iter().fold(0.0f64, |m, v| m.max(v.abs())));
    let mad = median(dev.clone());
    let s = 1.4826 * mad / std::f64::consts::SQRT_2;
    if s > dev_scale * 1e-12 {
        return Some(s);
    }
    let mean_abs: f64 = dev.iter().sum::<f64>() / dev.len() as f64;
    let s_mean = (std::f64::consts::PI / 2.0).sqrt() * mean_abs / std::f64::consts::SQRT_2;
    if s_mean > dev_scale * 1e-12 {
        return Some(s_mean);
    }
    let med_y = median(y.to_vec());
    let dev_y: Vec<f64> = y.iter().map(|v| (v - med_y).abs()).collect();
    let y_scale = dev_y.iter().fold(0.0f64, |m, v| m.max(*v));
    let s2 = 1.4826 * median(dev_y);
    if s2 > y_scale * 1e-12 {
        Some(s2)
    } else {
        None
    }
}
#[derive(Debug, Clone, Copy)]
pub struct CusumConfig {
    pub k_sigma: f64,
    pub h_sigma: f64,
    pub min_gap: usize,
    pub rebaseline_window: usize,
}
impl Default for CusumConfig {
    fn default() -> Self {
        CusumConfig {
            k_sigma: 0.5,
            h_sigma: 5.0,
            min_gap: 7,
            rebaseline_window: 10,
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct CusumAlarm {
    pub index: usize,
    pub direction: i8,
    pub stat_sigma: f64,
}
pub fn cusum(y: &[f64], cfg: &CusumConfig) -> Vec<CusumAlarm> {
    if y.len() < 2 {
        return vec![];
    }
    // direct-API guards: invalid config falls back to documented defaults
    // (handle_op rejects instead); non-finite samples are replaced by the
    // finite median so one bad sample cannot swallow or NaN the alarms
    let d = CusumConfig::default();
    let cfg_owned;
    let cfg = if (cfg.k_sigma.is_finite() && cfg.k_sigma >= 0.0)
        && (cfg.h_sigma.is_finite() && cfg.h_sigma > 0.0)
        && !(1..=2).contains(&cfg.rebaseline_window)
    {
        cfg
    } else {
        cfg_owned = CusumConfig {
            k_sigma: if cfg.k_sigma.is_finite() && cfg.k_sigma >= 0.0 {
                cfg.k_sigma
            } else {
                d.k_sigma
            },
            h_sigma: if cfg.h_sigma.is_finite() && cfg.h_sigma > 0.0 {
                cfg.h_sigma
            } else {
                d.h_sigma
            },
            // Wave121: window 1..=2 can never rebaseline (handle_op
            // rejects it); direct API falls back to the default.
            rebaseline_window: if (1..=2).contains(&cfg.rebaseline_window) {
                d.rebaseline_window
            } else {
                cfg.rebaseline_window
            },
            ..*cfg
        };
        &cfg_owned
    };
    if y.iter().any(|v| !v.is_finite()) {
        let finite: Vec<f64> = y.iter().copied().filter(|v| v.is_finite()).collect();
        if finite.len() < 2 {
            return vec![];
        }
        let fill = median(finite);
        let cleaned: Vec<f64> = y
            .iter()
            .map(|v| if v.is_finite() { *v } else { fill })
            .collect();
        return cusum(&cleaned, cfg);
    }
    // CUSUM in sigma units is scale-invariant; rescale extreme magnitudes
    // so diffs/medians cannot overflow to inf/NaN (huge) or fall under the
    // robust_sigma 1.0 fallback (tiny). Ordinary magnitudes untouched.
    let max_abs = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if max_abs.is_finite() && (max_abs > 1e100 || (max_abs > 0.0 && max_abs < 1e-100)) {
        let scaled: Vec<f64> = y.iter().map(|v| v / max_abs).collect();
        return cusum_inner(&scaled, cfg);
    }
    cusum_inner(y, cfg)
}
fn cusum_inner(y: &[f64], cfg: &CusumConfig) -> Vec<CusumAlarm> {
    let mut mu0 = median(y.to_vec());
    let mut sigma = robust_sigma(y);
    let (mut s_pos, mut s_neg) = (0.0f64, 0.0f64);
    let mut alarms = Vec::new();
    let mut last_alarm: Option<usize> = None;
    let mut rebaseline: Option<(usize, usize)> = None;
    for (i, &v) in y.iter().enumerate() {
        if let Some((trigger, start)) = rebaseline {
            if i == trigger {
                rebaseline = None;
                let window = &y[start..=i];
                if window.len() >= 3 {
                    mu0 = median(window.to_vec());
                    sigma = robust_sigma(window);
                    s_pos = 0.0;
                    s_neg = 0.0;
                }
            }
        }
        let k = cfg.k_sigma * sigma;
        let h = cfg.h_sigma * sigma;
        let d = v - mu0;
        s_pos = (s_pos + d - k).max(0.0);
        s_neg = (s_neg + d + k).min(0.0);
        let gap_ok = last_alarm.is_none_or(|l| i - l >= cfg.min_gap);
        if gap_ok && s_pos > h {
            alarms.push(CusumAlarm {
                index: i,
                direction: 1,
                stat_sigma: s_pos / sigma,
            });
            s_pos = 0.0;
            s_neg = 0.0;
            last_alarm = Some(i);
            if rebaseline.is_none() && cfg.rebaseline_window > 0 {
                rebaseline = Some((i.saturating_add(cfg.rebaseline_window), i + 1));
            }
        } else if gap_ok && s_neg < -h {
            alarms.push(CusumAlarm {
                index: i,
                direction: -1,
                stat_sigma: s_neg / sigma,
            });
            s_pos = 0.0;
            s_neg = 0.0;
            last_alarm = Some(i);
            if rebaseline.is_none() && cfg.rebaseline_window > 0 {
                rebaseline = Some((i.saturating_add(cfg.rebaseline_window), i + 1));
            }
        }
    }
    alarms
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "cusum" => {
            check_fields(
                input,
                &[
                    "series",
                    "k_sigma",
                    "h_sigma",
                    "min_gap",
                    "rebaseline_window",
                ],
            )?;
            // Config scalars validated before the series (wave87:
            // mistyped config was masked by a malformed series).
            // absent fields keep defaults; present-but-mistyped or
            // out-of-range fields are rejected, not silently defaulted
            let d = CusumConfig::default();
            let opt_f64 = |key: &str, default: f64| -> Result<f64, OrganelleError> {
                match input.get(key) {
                    None => Ok(default),
                    Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                        err(format!("{key} must be a finite number, got {}", shape(v)))
                    }),
                }
            };
            let opt_usize = |key: &str, default: usize| -> Result<usize, OrganelleError> {
                match input.get(key) {
                    None => Ok(default),
                    Some(v) => v
                        .as_u64()
                        .filter(|x| *x <= 1_000_000)
                        .map(|x| x as usize)
                        .ok_or_else(|| {
                            err(format!(
                                "{key} must be an integer 0..=1000000, got {}",
                                shape(v)
                            ))
                        }),
                }
            };
            let cfg = CusumConfig {
                k_sigma: opt_f64("k_sigma", d.k_sigma)?,
                h_sigma: opt_f64("h_sigma", d.h_sigma)?,
                min_gap: opt_usize("min_gap", d.min_gap)?,
                rebaseline_window: opt_usize("rebaseline_window", d.rebaseline_window)?,
            };
            if !(0.0..=1e6).contains(&cfg.k_sigma)
                || (cfg.k_sigma == 0.0 && cfg.k_sigma.is_sign_negative())
                || !(cfg.h_sigma > 0.0 && cfg.h_sigma <= 1e6)
            {
                return Err(err("k_sigma must be in [0,1e6], h_sigma in (0,1e6]"));
            }
            if (1..=2).contains(&cfg.rebaseline_window) {
                return Err(err("rebaseline_window must be 0 (disabled) or >= 3"));
            }
            let series_v = field(input, "series")?;
            let raw_series = series_v
                .as_array()
                .ok_or_else(|| err(format!("series must be an array, got {}", shape(series_v))))?;
            if raw_series.len() > 100_000 {
                return Err(err("series too long (max 100000)"));
            }
            // Wave156: name the element index + actual shape; a
            // mistyped element was masked as a generic range error.
            let y: Vec<f64> = raw_series
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| {
                        err(format!(
                            "series[{i}] must be a finite number, got {}",
                            shape(v)
                        ))
                    })
                })
                .collect::<Result<_, _>>()?;
            let alarms = cusum(&y, &cfg);
            Ok(
                serde_json::json!({"alarms": alarms.iter().map(|a| serde_json::json!(
                {"index": a.index, "direction": a.direction, "stat_sigma": a.stat_sigma})).collect::<Vec<_>>(),
                "n": y.len()}),
            )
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
        name: "cusum".to_string(),
        codon: "cu".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference two-sided CUSUM change detection organelle (inventory A30); series[i] element shape distinct from range; error echoes no invisible/control; missing/null/mistyped fields distinct"
            .to_string(),
        contracts: vec![Contract {
            op: "cusum".to_string(),
            description: "two-sided CUSUM alarms with re-baselining".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["series"],"properties":{"series":{"type":"array","maxItems":100000,"items":{"type":"number"}},"k_sigma":{"type":"number","minimum":0,"maximum":1000000},"h_sigma":{"type":"number","minimum":0,"maximum":1000000},"min_gap":{"type":"integer","minimum":0,"maximum":1000000},"rebaseline_window":{"type":"integer","minimum":0,"maximum":1000000}}}),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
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
    use super::*;
    #[test]
    fn known() {
        let mut y = vec![0.0; 60];
        y.extend(vec![5.0; 60]);
        y.extend(vec![0.0; 60]);
        for (i, v) in y.iter_mut().enumerate() {
            *v += ((i * 13) % 5) as f64 * 0.05;
        }
        let a = cusum(&y, &CusumConfig::default());
        assert!(
            a.iter()
                .any(|x| x.direction == 1 && (55..75).contains(&x.index)),
            "{a:?}"
        );
        assert!(
            a.iter()
                .any(|x| x.direction == -1 && (115..135).contains(&x.index)),
            "{a:?}"
        );
        assert!(cusum(&vec![2.0; 200], &CusumConfig::default()).is_empty());
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
