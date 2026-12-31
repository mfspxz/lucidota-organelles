//! ref-vfe (codon `ve`) — exact port of
//! remote-migrations/diogenes/ALGOS/variational_free_energy.py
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn finite(x: f64, what: &str) -> Result<f64, OrganelleError> {
    if x.is_finite() {
        Ok(nz(x))
    } else {
        Err(err(format!("{what} not finite")))
    }
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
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
    // Borrowed shape cap before converting any element: a mistyped
    // element masked the cap error and conversion allocated first.
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    let mut total: usize = 0;
    for r in rows {
        if let Some(a) = r.as_array() {
            total = total.saturating_add(a.len());
        }
    }
    if rows.len() > 100_000 || total > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    rows.iter().map(f64_list).collect()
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
fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    // Wave112: terms summed in input order lost small terms against a
    // large head term (1e16 + 100x1 - 1e16 = 0); ascending order.
    let mut terms: Vec<f64> = a.iter().zip(b).map(|(u, v)| u * v).collect();
    terms.sort_by(|x, y| {
        x.abs()
            .partial_cmp(&y.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let direct: f64 = terms.iter().sum();
    if direct.is_finite() {
        return direct;
    }
    // Term overflow (inf + -inf = NaN) losing a finite dot: rescale.
    let ma = a.iter().map(|u| u.abs()).fold(0.0, f64::max);
    let mb = b.iter().map(|v| v.abs()).fold(0.0, f64::max);
    if ma == 0.0 || mb == 0.0 {
        return direct;
    }
    let mut scaled: Vec<f64> = a.iter().zip(b).map(|(u, v)| (u / ma) * (v / mb)).collect();
    scaled.sort_by(|x, y| {
        x.abs()
            .partial_cmp(&y.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let s: f64 = scaled.iter().sum();
    s * ma * mb
}
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter().map(|row| scaled_dot(row, x)).collect()
}
fn ascending_sum(mut terms: Vec<f64>) -> f64 {
    // Wave112: input-order summation lost small terms (2^55 + 100x1).
    terms.sort_by(|a, b| {
        a.abs()
            .partial_cmp(&b.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    terms.iter().sum()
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

fn broadcast(input: &Value, keys: &[&str]) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let mut cols: Vec<Vec<f64>> = Vec::new();
    let mut n = 1usize;
    for k in keys {
        let v = if input[*k].is_array() {
            f64_list(&input[*k])?
        } else {
            vec![num(input, k)?]
        };
        if v.is_empty() {
            return Err(err(format!("{k} must not be empty")));
        }
        n = n.max(v.len());
        cols.push(v);
    }
    if cols.iter().any(|c| c.len() != 1 && c.len() != n) {
        return Err(err("broadcast lengths must be 1 or the maximum length"));
    }
    Ok(cols
        .iter()
        .map(|c| (0..n).map(|i| c[i.min(c.len() - 1)]).collect())
        .collect())
}
fn kl(mu_q: &[f64], sigma_q: &[f64], mu_p: &[f64], sigma_p: &[f64]) -> Result<f64, OrganelleError> {
    if sigma_q.iter().chain(sigma_p).any(|s| *s <= 0.0) {
        return Err(err("Standard deviations must be strictly positive."));
    }
    let direct: f64 = ascending_sum(
        (0..mu_q.len())
            .map(|i| {
                (sigma_p[i] / sigma_q[i]).ln()
                    + (sigma_q[i] * sigma_q[i] + (mu_q[i] - mu_p[i]).powi(2))
                        / (2.0 * sigma_p[i] * sigma_p[i])
                    - 0.5
            })
            .collect(),
    );
    if direct.is_finite() {
        return finite(direct, "kl");
    }
    // Scaled fallback: sigma^2 overflowed although KL is finite
    // (equal 1e308 sigmas). Direct formula unchanged when finite.
    finite(
        ascending_sum(
            (0..mu_q.len())
                .map(|i| {
                    sigma_p[i].ln() - sigma_q[i].ln()
                        + 0.5
                            * ((sigma_q[i] / sigma_p[i]).powi(2)
                                + (mu_q[i] / sigma_p[i] - mu_p[i] / sigma_p[i]).powi(2))
                        - 0.5
                })
                .collect(),
        ),
        "kl",
    )
}
fn recon(mu_q: &[f64], obs: &[f64], sigma_obs: &[f64]) -> f64 {
    let direct: f64 = ascending_sum(
        (0..obs.len())
            .map(|i| {
                0.5 * ((obs[i] - mu_q[i]).powi(2) / sigma_obs[i].powi(2))
                    + 0.5 * (2.0 * std::f64::consts::PI * sigma_obs[i].powi(2)).ln()
            })
            .collect(),
    );
    if direct.is_finite() {
        return direct;
    }
    // Scaled fallback: sigma_obs^2 overflowed/underflowed inside
    // ln(2*pi*sigma^2) although the term is finite at both extremes.
    ascending_sum(
        (0..obs.len())
            .map(|i| {
                0.5 * (obs[i] / sigma_obs[i] - mu_q[i] / sigma_obs[i]).powi(2)
                    + 0.5 * (2.0 * std::f64::consts::PI).ln()
                    + sigma_obs[i].ln()
            })
            .collect(),
    )
}
fn free_energy(
    mu_q: &[f64],
    sigma_q: &[f64],
    mu_p: &[f64],
    sigma_p: &[f64],
    obs: &[f64],
    sigma_obs: &[f64],
) -> Result<f64, OrganelleError> {
    if sigma_obs.iter().any(|s| *s <= 0.0) {
        return Err(err("sigma_obs must be strictly positive."));
    }
    finite(
        kl(mu_q, sigma_q, mu_p, sigma_p)? + recon(mu_q, obs, sigma_obs),
        "free_energy",
    )
}
fn free_energy_active(
    mu_q: &[f64],
    sigma_q: &[f64],
    mu_p: &[f64],
    obs: &[f64],
    sigma_obs: &[f64],
) -> Result<f64, OrganelleError> {
    // Wave112: sigma_p = sigma_q*10 overflowed to inf for sigma_q near
    // f64::MAX although KL with sigma_p=10*sigma_q is finite:
    // ln(10) - 0.495 + ((mu_q-mu_p)/sigma_q)^2 / 200 per dimension.
    if sigma_q.iter().any(|s| *s <= 0.0) {
        return Err(err("Standard deviations must be strictly positive."));
    }
    if sigma_obs.iter().any(|s| *s <= 0.0) {
        return Err(err("sigma_obs must be strictly positive."));
    }
    let kl_active = ascending_sum(
        (0..mu_q.len())
            .map(|i| {
                10.0f64.ln() - 0.495 + (mu_q[i] / sigma_q[i] - mu_p[i] / sigma_q[i]).powi(2) / 200.0
            })
            .collect(),
    );
    finite(kl_active + recon(mu_q, obs, sigma_obs), "free_energy")
}
fn belief_update(input: &Value, mu_q: &[f64], obs: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    // Optional first: mistyped eta was masked by malformed A/shape.
    let eta = num_or(input, "eta", 0.1)?;
    let a = matrix(&input["A"])?;
    let sigma_obs = if input["sigma_obs"].is_array() {
        f64_list(&input["sigma_obs"])?
    } else {
        vec![num(input, "sigma_obs")?]
    };
    if sigma_obs.is_empty() || sigma_obs.iter().any(|s| *s <= 0.0) {
        return Err(err("sigma_obs must be strictly positive."));
    }
    if sigma_obs.len() != 1 && sigma_obs.len() != obs.len() {
        return Err(err("sigma_obs length must be 1 or match obs"));
    }
    if mu_q.is_empty() || obs.is_empty() {
        return Err(err("mu_q and obs must be non-empty"));
    }
    if a.len() != obs.len() || a.iter().any(|r| r.len() != mu_q.len()) {
        return Err(err("A shape incompatible with obs and mu_q."));
    }
    let pred = matvec(&a, mu_q);
    let weighted: Vec<f64> = obs
        .iter()
        .zip(&pred)
        .enumerate()
        // Wave112: sigma_obs^2 under/overflowed; sequential quotient.
        .map(|(i, (o, p))| {
            let s = sigma_obs[i.min(sigma_obs.len() - 1)];
            (o / s - p / s) / s
        })
        .collect();
    // grad = -A^T (precision * pred_error); mu_new = mu - eta*grad
    let out: Vec<f64> = mu_q
        .iter()
        .enumerate()
        .map(|(j, mu)| {
            let grad = -ascending_sum(a.iter().zip(&weighted).map(|(row, w)| row[j] * w).collect());
            mu - eta * grad
        })
        .collect();
    out.iter().map(|x| finite(*x, "mu_q_new")).collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "kl" => {
            check_fields(input, &["mu_q", "sigma_q", "mu_p", "sigma_p"])?;
            let c = broadcast(input, &["mu_q", "sigma_q", "mu_p", "sigma_p"])?;
            Ok(serde_json::json!({"kl": kl(&c[0], &c[1], &c[2], &c[3])?}))
        }
        "free_energy" => {
            check_fields(
                input,
                &["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],
            )?;
            let c = broadcast(
                input,
                &["mu_q", "sigma_q", "mu_p", "sigma_p", "obs", "sigma_obs"],
            )?;
            Ok(serde_json::json!({"free_energy":
                free_energy(&c[0], &c[1], &c[2], &c[3], &c[4], &c[5])?}))
        }
        "belief_update" => {
            check_fields(input, &["mu_q", "obs", "A", "sigma_obs", "eta"])?;
            let _ = num_or(input, "eta", 0.1)?;
            let mu_q = if input["mu_q"].is_array() {
                f64_list(&input["mu_q"])?
            } else {
                vec![num(input, "mu_q")?]
            };
            let obs = if input["obs"].is_array() {
                f64_list(&input["obs"])?
            } else {
                vec![num(input, "obs")?]
            };
            let new = belief_update(input, &mu_q, &obs)?;
            if new.len() == 1 {
                Ok(serde_json::json!({"mu_q_new": new[0]}))
            } else {
                Ok(serde_json::json!({"mu_q_new": new}))
            }
        }
        "active_inference" => {
            check_fields(
                input,
                &[
                    "mu_q",
                    "sigma_q",
                    "obs",
                    "A",
                    "sigma_obs",
                    "obs_plus",
                    "obs_minus",
                    "eta_belief",
                    "eta_action",
                ],
            )?;
            // Optionals first: mistyped etas masked by required fields.
            let eta_belief = num_or(input, "eta_belief", 0.1)?;
            let eta_action = num_or(input, "eta_action", 0.05)?;
            // world_fn supplied as obs_plus=world_fn(+eps), obs_minus=world_fn(-eps)
            let c = broadcast(input, &["mu_q", "sigma_q", "obs", "sigma_obs"])?;
            let (mu_q, sigma_q, obs, sigma_obs) = (&c[0], &c[1], &c[2], &c[3]);
            let f_current = free_energy_active(mu_q, sigma_q, mu_q, obs, sigma_obs)?;
            let mut sub = input.clone();
            sub["eta"] = serde_json::json!(eta_belief);
            let mu_new = belief_update(&sub, mu_q, obs)?;
            let obs_plus = broadcast(input, &["obs_plus"])?[0].clone();
            let obs_minus = broadcast(input, &["obs_minus"])?[0].clone();
            if (obs_plus.len() != 1 && obs_plus.len() != obs.len())
                || (obs_minus.len() != 1 && obs_minus.len() != obs.len())
            {
                return Err(err("obs_plus/obs_minus length must be 1 or match obs"));
            }
            let expand = |v: &[f64]| {
                (0..obs.len())
                    .map(|i| v[i.min(v.len() - 1)])
                    .collect::<Vec<_>>()
            };
            let f_plus = free_energy_active(&mu_new, sigma_q, mu_q, &expand(&obs_plus), sigma_obs)?;
            let f_minus =
                free_energy_active(&mu_new, sigma_q, mu_q, &expand(&obs_minus), sigma_obs)?;
            let df_da = (f_plus - f_minus) / (2.0 * 0.001);
            Ok(serde_json::json!({"mu_q_new": mu_new,
                "action": finite(-eta_action * df_da, "action")?,
                "free_energy": f_current}))
        }
        "precision_weighted" => {
            check_fields(input, &["predictions", "obs_list", "precisions"])?;
            let preds = matrix(&input["predictions"])?;
            let obs = matrix(&input["obs_list"])?;
            let precs = f64_list(&input["precisions"])?;
            if preds.len() != obs.len() || preds.len() != precs.len() {
                return Err(err("predictions, obs_list, and precisions must \
                    have equal length."));
            }
            if preds.iter().zip(&obs).any(|(p, o)| p.len() != o.len()) {
                return Err(err(
                    "prediction and observation rows must have equal length.",
                ));
            }
            if preds.is_empty() || preds.iter().any(|p| p.is_empty()) {
                return Err(err("predictions must be non-empty with non-empty rows"));
            }
            if precs.iter().any(|p| *p < 0.0) {
                return Err(err("Precision (inverse variance) must be non-negative."));
            }
            let errors: Vec<Vec<f64>> = preds
                .iter()
                .zip(&obs)
                .zip(&precs)
                .map(|((p, o), prec)| {
                    p.iter()
                        .zip(o)
                        .map(|(pi, oi)| {
                            // Wave112: (oi-pi) overflowed before scaling.
                            let diff = oi - pi;
                            let v = if diff.is_finite() {
                                prec * diff
                            } else {
                                (oi * 0.5 - pi * 0.5) * prec * 2.0
                            };
                            finite(v, "errors")
                        })
                        .collect::<Result<_, _>>()
                })
                .collect::<Result<_, _>>()?;
            Ok(serde_json::json!({"errors": errors}))
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "vfe".to_string(),
        codon: "ve".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference variational free energy organelle (ALGOS variational_free_energy.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "kl".to_string(),
                description: "KL(q||p) Gaussian sum".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q","sigma_q","mu_p","sigma_p"],"properties":{"mu_q":{"description":"number or number array (broadcast to common length)"},"sigma_q":{"description":"number or number array (broadcast to common length)"},"mu_p":{"description":"number or number array (broadcast to common length)"},"sigma_p":{"description":"number or number array (broadcast to common length)"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "free_energy".to_string(),
                description: "KL + reconstruction".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q","sigma_q","mu_p","sigma_p","obs","sigma_obs"],"properties":{"mu_q":{"description":"number or number array (broadcast to common length)"},"sigma_q":{"description":"number or number array (broadcast to common length)"},"mu_p":{"description":"number or number array (broadcast to common length)"},"sigma_p":{"description":"number or number array (broadcast to common length)"},"obs":{"description":"number or number array (broadcast to common length)"},"sigma_obs":{"description":"number or number array (broadcast to common length)"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "belief_update".to_string(),
                description: "Gradient belief update".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q","obs","A","sigma_obs"],"properties":{"mu_q":{"description":"number or number array (broadcast to common length)"},"obs":{"description":"number or number array (broadcast to common length)"},"A":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"sigma_obs":{"description":"number or number array (broadcast to common length)"},"eta":{"type":"number","default":0.1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "active_inference".to_string(),
                description: "Belief+action step, supplied world obs".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["mu_q","sigma_q","obs","A","sigma_obs","obs_plus","obs_minus"],"properties":{"mu_q":{"description":"number or number array (broadcast to common length)"},"sigma_q":{"description":"number or number array (broadcast to common length)"},"obs":{"description":"number or number array (broadcast to common length)"},"A":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"sigma_obs":{"description":"number or number array (broadcast to common length)"},"obs_plus":{"description":"number or number array (broadcast to common length)"},"obs_minus":{"description":"number or number array (broadcast to common length)"},"eta_belief":{"type":"number","default":0.1},"eta_action":{"type":"number","default":0.05}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "precision_weighted".to_string(),
                description: "Precision-weighted errors".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["predictions","obs_list","precisions"],"properties":{"predictions":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"obs_list":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number"}}},"precisions":{"type":"array","maxItems":100000,"minItems":1,"items":{"type":"number","minimum":0}}}}),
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
