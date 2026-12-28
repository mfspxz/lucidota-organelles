//! ref-dendritic (codon `dn`) — exact port of
//! remote-migrations/diogenes/ALGOS/dendritic_compartment.py
//! (batch8 lane Z). ReadOnly, Proven.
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

fn gates(v: f64) -> [f64; 6] {
    let dv_m = v + 40.0;
    let alpha_m = if dv_m.abs() < 1e-7 {
        1.0
    } else {
        0.1 * dv_m / (1.0 - (-dv_m / 10.0).exp())
    };
    let beta_m = 4.0 * (-(v + 65.0) / 18.0).exp();
    let alpha_h = 0.07 * (-(v + 65.0) / 20.0).exp();
    let beta_h = 1.0 / (1.0 + (-(v + 35.0) / 10.0).exp());
    let dv_n = v + 55.0;
    let alpha_n = if dv_n.abs() < 1e-7 {
        0.1
    } else {
        0.01 * dv_n / (1.0 - (-dv_n / 10.0).exp())
    };
    let beta_n = 0.125 * (-(v + 65.0) / 80.0).exp();
    [alpha_m, beta_m, alpha_h, beta_h, alpha_n, beta_n]
}
#[allow(clippy::too_many_arguments)] // private state-step fn; param struct would be a refactor
fn step(
    v: f64,
    m: f64,
    h: f64,
    n: f64,
    adj: &[(f64, f64)],
    i_syn: f64,
    c_m: f64,
    g_l: f64,
    e_l: f64,
    dt: f64,
) -> (f64, [f64; 3]) {
    let [am, bm, ah, bh, an, bn] = gates(v);
    let i_na = 120.0 * m.powi(3) * h * (v - 50.0);
    let i_k = 36.0 * n.powi(4) * (v - (-77.0));
    let i_l = g_l * (v - e_l);
    let i_axial: f64 = adj.iter().map(|(vj, g)| g * (vj - v)).sum();
    let dv = (-(i_na + i_k + i_l) + i_axial + i_syn) / c_m;
    (
        v + dt * dv,
        [
            (m + dt * (am * (1.0 - m) - bm * m)).clamp(0.0, 1.0),
            (h + dt * (ah * (1.0 - h) - bh * h)).clamp(0.0, 1.0),
            (n + dt * (an * (1.0 - n) - bn * n)).clamp(0.0, 1.0),
        ],
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "currents" => {
            let v = num(input, "V")?;
            Ok(serde_json::json!({
                "I_Na": num_or(input, "g_Na", 120.0)? * num(input, "m")?.powi(3)
                    * num(input, "h")? * (v - num_or(input, "E_Na", 50.0)?),
                "I_K": num_or(input, "g_K", 36.0)? * num(input, "n")?.powi(4)
                    * (v - num_or(input, "E_K", -77.0)?),
                "I_L": num_or(input, "g_L", 0.3)?
                    * (v - num_or(input, "E_L", -54.4)?)}))
        }
        "gates" => {
            let g = gates(num(input, "V")?);
            Ok(serde_json::json!({"alpha_m": g[0], "beta_m": g[1],
                "alpha_h": g[2], "beta_h": g[3],
                "alpha_n": g[4], "beta_n": g[5]}))
        }
        "step" => {
            let adj: Vec<(f64, f64)> = input["adj_V"]
                .as_array()
                .ok_or_else(|| err("adj_V required"))?
                .iter()
                .map(|p| {
                    Ok((
                        p[0].as_f64().ok_or_else(|| err("adj V"))?,
                        p[1].as_f64().ok_or_else(|| err("adj g"))?,
                    ))
                })
                .collect::<Result<_, OrganelleError>>()?;
            let gating = &input["gating"];
            let (v_new, g) = step(
                num(input, "V")?,
                gating["m"].as_f64().ok_or_else(|| err("gating.m"))?,
                gating["h"].as_f64().ok_or_else(|| err("gating.h"))?,
                gating["n"].as_f64().ok_or_else(|| err("gating.n"))?,
                &adj,
                num(input, "I_syn")?,
                num_or(input, "C_m", 1.0)?,
                num_or(input, "g_L", 0.3)?,
                num_or(input, "E_L", -65.0)?,
                num_or(input, "dt", 0.025)?,
            );
            Ok(serde_json::json!({"V_new": v_new,
                "gating": {"m": g[0], "h": g[1], "n": g[2]}}))
        }
        "simulate" => {
            let nodes = str_list(&input["node_order"])?;
            let dt = num_or(input, "dt", 0.025)?;
            let total_t = num_or(input, "T", 100.0)?;
            let n_steps = (total_t / dt) as usize;
            let mut v: std::collections::BTreeMap<String, f64> = nodes
                .iter()
                .map(|n| (n.clone(), input["V0"][n].as_f64().unwrap_or(-65.0)))
                .collect();
            let mut gating: std::collections::BTreeMap<String, [f64; 3]> = nodes
                .iter()
                .map(|n| {
                    let g = gates(v[n]);
                    (
                        n.clone(),
                        [
                            g[0] / (g[0] + g[1]),
                            g[2] / (g[2] + g[3]),
                            g[4] / (g[4] + g[5]),
                        ],
                    )
                })
                .collect();
            let mut traces: std::collections::BTreeMap<String, Vec<f64>> =
                nodes.iter().map(|n| (n.clone(), vec![v[n]])).collect();
            for s in 0..n_steps {
                let v_prev = v.clone();
                for node in &nodes {
                    let adj: Vec<(f64, f64)> = input["adj"][node]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|p| {
                                    (
                                        v_prev[p[0].as_str().unwrap_or("")],
                                        p[1].as_f64().unwrap_or(0.0),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let i_syn = input["I_syn"][node]
                        .as_array()
                        .and_then(|a| a.get(s))
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.0);
                    let g = gating[node];
                    let (v_new, g_new) = step(
                        v_prev[node],
                        g[0],
                        g[1],
                        g[2],
                        &adj,
                        i_syn,
                        1.0,
                        0.3,
                        -65.0,
                        dt,
                    );
                    v.insert(node.clone(), v_new);
                    gating.insert(node.clone(), g_new);
                    traces.get_mut(node).unwrap().push(v_new);
                }
            }
            Ok(serde_json::json!({"V_traces": traces, "n_steps": n_steps}))
        }
        "build_linear" => {
            let n = input["n_compartments"]
                .as_i64()
                .ok_or_else(|| err("n_compartments required"))?;
            let g = num_or(input, "g_axial", 0.1)?;
            let mut adj = serde_json::Map::new();
            for i in 0..n {
                let mut nbs = Vec::new();
                if i > 0 {
                    nbs.push(serde_json::json!([i - 1, g]));
                }
                if i < n - 1 {
                    nbs.push(serde_json::json!([i + 1, g]));
                }
                adj.insert(i.to_string(), Value::Array(nbs));
            }
            Ok(serde_json::json!({"adj": Value::Object(adj)}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "dendritic".to_string(),
        codon: "dn".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference dendritic compartment HH organelle (ALGOS dendritic_compartment.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "currents".to_string(),
                description: "Na/K/leak currents".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["V", "m", "h", "n"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "gates".to_string(),
                description: "Alpha/beta gate rates".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["V"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One compartment Euler step".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["V", "gating", "adj_V", "I_syn"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "simulate".to_string(),
                description: "Tree simulation traces".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["node_order", "adj", "V0", "I_syn"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "build_linear".to_string(),
                description: "Linear dendrite adjacency".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["n_compartments"]}),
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
