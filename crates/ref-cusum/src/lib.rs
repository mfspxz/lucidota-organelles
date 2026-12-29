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

pub fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}
pub fn robust_sigma(y: &[f64]) -> f64 {
    if y.len() < 2 {
        return 1.0;
    }
    let diffs: Vec<f64> = y.windows(2).map(|w| w[1] - w[0]).collect();
    let med = median(diffs.clone());
    let mad = median(diffs.iter().map(|d| (d - med).abs()).collect());
    let s = 1.4826 * mad / std::f64::consts::SQRT_2;
    if s > 1e-12 {
        return s;
    }
    let mean_abs: f64 = diffs.iter().map(|d| (d - med).abs()).sum::<f64>() / diffs.len() as f64;
    let s_mean = (std::f64::consts::PI / 2.0).sqrt() * mean_abs / std::f64::consts::SQRT_2;
    if s_mean > 1e-12 {
        return s_mean;
    }
    let med_y = median(y.to_vec());
    let mad_y = median(y.iter().map(|v| (v - med_y).abs()).collect());
    let s2 = 1.4826 * mad_y;
    if s2 > 1e-12 {
        s2
    } else {
        1.0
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
            if rebaseline.is_none() {
                rebaseline = Some((i + cfg.rebaseline_window, i + 1));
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
            if rebaseline.is_none() {
                rebaseline = Some((i + cfg.rebaseline_window, i + 1));
            }
        }
    }
    alarms
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "cusum" => {
            let y: Vec<f64> = input["series"]
                .as_array()
                .ok_or_else(|| err("series required"))?
                .iter()
                .map(|v| {
                    v.as_f64()
                        .filter(|x| x.is_finite())
                        .ok_or_else(|| err("series must be finite numbers"))
                })
                .collect::<Result<_, _>>()?;
            let d = CusumConfig::default();
            let cfg = CusumConfig {
                k_sigma: input["k_sigma"].as_f64().unwrap_or(d.k_sigma),
                h_sigma: input["h_sigma"].as_f64().unwrap_or(d.h_sigma),
                min_gap: input["min_gap"]
                    .as_u64()
                    .map(|x| x as usize)
                    .unwrap_or(d.min_gap),
                rebaseline_window: input["rebaseline_window"]
                    .as_u64()
                    .map(|x| x as usize)
                    .unwrap_or(d.rebaseline_window),
            };
            let alarms = cusum(&y, &cfg);
            Ok(
                serde_json::json!({"alarms": alarms.iter().map(|a| serde_json::json!(
                {"index": a.index, "direction": a.direction, "stat_sigma": a.stat_sigma})).collect::<Vec<_>>(),
                "n": y.len()}),
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cusum".to_string(),
        codon: "cu".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference two-sided CUSUM change detection organelle (inventory A30)"
            .to_string(),
        contracts: vec![Contract {
            op: "cusum".to_string(),
            description: "two-sided CUSUM alarms with re-baselining".to_string(),
            input_schema: serde_json::json!({"type":"object","required":["series"]}),
            mutation_class: None,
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
