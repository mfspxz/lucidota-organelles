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
use std::collections::BTreeMap;
fn nums(v: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{key}: array of numbers required")))?;
    a.iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err(format!("{key}: finite numbers only")))
        })
        .collect()
}
/// Dominant period = modal inter-arrival diff (ties: smallest diff);
/// regularity = fraction of diffs within `tol` of it (relative if tol<1? no:
/// absolute, caller-owned — no hidden policy).
pub fn detect(ts: &[f64], tol: f64) -> Result<Value, OrganelleError> {
    if ts.len() < 3 {
        return Err(err("detect: at least 3 timestamps required"));
    }
    if tol.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !tol.is_finite() {
        return Err(err("detect: tolerance must be positive finite"));
    }
    let mut s = ts.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let diffs: Vec<f64> = s.windows(2).map(|w| w[1] - w[0]).collect();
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
    let mean = diffs.iter().sum::<f64>() / diffs.len() as f64;
    let var = diffs.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / diffs.len() as f64;
    let mut sd = diffs.clone();
    sd.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = if sd.len() % 2 == 1 {
        sd[sd.len() / 2]
    } else {
        (sd[sd.len() / 2 - 1] + sd[sd.len() / 2]) / 2.0
    };
    let mut bins: Vec<_> = hist.values().collect();
    bins.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    Ok(
        serde_json::json!({"n":s.len(),"diffs":diffs.len(),"period":period,"mode_count":mode_count,
      "regularity":regularity,"periodic":regularity>=0.8 && period>0.0,
      "mean":mean,"median":median,"std":var.sqrt(),"min":sd[0],"max":sd[sd.len()-1],
      "histogram":bins.iter().map(|(d,c)|serde_json::json!({"diff":d,"count":c})).collect::<Vec<_>>()}),
    )
}
pub fn histogram(vals: &[f64], width: f64) -> Result<Value, OrganelleError> {
    if vals.is_empty() {
        return Err(err("histogram: values required"));
    }
    if width.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !width.is_finite() {
        return Err(err("histogram: bin_width must be positive finite"));
    }
    let mut bins: BTreeMap<i64, usize> = BTreeMap::new();
    for v in vals {
        *bins.entry((v / width).floor() as i64).or_insert(0) += 1;
    }
    Ok(serde_json::json!({"total":vals.len(),"bin_width":width,
      "bins":bins.iter().map(|(k,c)|serde_json::json!({"lo":*k as f64*width,"hi":(*k+1) as f64*width,"count":c})).collect::<Vec<_>>()}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "detect" => detect(
            &nums(&input["timestamps"], "timestamps")?,
            input["tolerance"]
                .as_f64()
                .ok_or_else(|| err("tolerance required"))?,
        ),
        "histogram" => histogram(
            &nums(&input["values"], "values")?,
            input["bin_width"]
                .as_f64()
                .ok_or_else(|| err("bin_width required"))?,
        ),
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "periodicity".to_string(), codon: "cy".to_string(),
        version: "1.0.0".to_string(), description: "Periodicity detection: inter-arrival histogram, dominant period, regularity (open-sable.periodicity-detection)".to_string(),
        contracts: vec![Contract { op: "detect".to_string(), description: "dominant period + regularity from timestamps".to_string(), input_schema: serde_json::json!({"type":"object"}), mutation_class: None, required_capability: None },
            Contract { op: "histogram".to_string(), description: "fixed-width value histogram".to_string(), input_schema: serde_json::json!({"type":"object"}), mutation_class: None, required_capability: None }],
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
