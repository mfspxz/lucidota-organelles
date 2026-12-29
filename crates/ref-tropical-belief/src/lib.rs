//! ref-tropical-belief (codon `mb`) — exact port of
//! remote-migrations/diogenes/ALGOS/tropical_map_belief.py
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

use std::collections::BTreeMap;
// -inf encoded as JSON null on input and output.
fn f64_list_inf(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number/null array required"))?
        .iter()
        .map(|x| {
            if x.is_null() {
                Ok(f64::NEG_INFINITY)
            } else {
                x.as_f64().ok_or_else(|| err("number/null required"))
            }
        })
        .collect()
}
fn matrix_inf(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix required"))?
        .iter()
        .map(f64_list_inf)
        .collect()
}
fn json_inf(v: &[f64]) -> Value {
    serde_json::json!(v
        .iter()
        .map(|x| if x.is_finite() {
            serde_json::json!(x)
        } else {
            Value::Null
        })
        .collect::<Vec<_>>())
}
fn t_matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| {
                    row.iter()
                        .zip(b)
                        .map(|(x, brow)| x + brow[j])
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect()
        })
        .collect()
}
type NodePositions = BTreeMap<String, (f64, f64)>;

fn nodes_of(input: &Value) -> Result<(Vec<String>, NodePositions), OrganelleError> {
    let mut order = Vec::new();
    if input.get("node_order").is_some() {
        order = str_list(&input["node_order"])?;
    }
    let mut nodes = BTreeMap::new();
    if let Some(obj) = input["nodes"].as_object() {
        for (k, v) in obj {
            let p = f64_list(v)?;
            nodes.insert(k.clone(), (p[0], p[1]));
            if !order.contains(k) {
                order.push(k.clone());
            }
        }
    }
    Ok((order, nodes))
}
fn edges_of(input: &Value) -> Result<Vec<(String, String)>, OrganelleError> {
    input["edges"]
        .as_array()
        .ok_or_else(|| err("edges required"))?
        .iter()
        .map(|e| {
            let p = str_list(e)?;
            if p.len() != 2 {
                return Err(err("edges are [a, b]"));
            }
            Ok((p[0].clone(), p[1].clone()))
        })
        .collect()
}
fn length(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn propagation(
    order: &[String],
    nodes: &BTreeMap<String, (f64, f64)>,
    edges: &[(String, String)],
    init: &BTreeMap<String, f64>,
) -> BTreeMap<String, f64> {
    let n = order.len();
    let index: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut a = vec![vec![f64::NEG_INFINITY; n]; n];
    for (u, v) in edges {
        let w = -length(nodes[u], nodes[v]);
        a[index[u.as_str()]][index[v.as_str()]] = w;
        a[index[v.as_str()]][index[u.as_str()]] = w;
    }
    let mut belief = vec![f64::NEG_INFINITY; n];
    for (name, v) in init {
        belief[index[name.as_str()]] = *v;
    }
    let b = belief.clone();
    for _ in 0..n.saturating_sub(1) {
        let col: Vec<Vec<f64>> = belief.iter().map(|v| vec![*v]).collect();
        let prop = t_matmul(&a, &col);
        belief = b.iter().zip(&prop).map(|(bi, pi)| bi.max(pi[0])).collect();
    }
    order
        .iter()
        .enumerate()
        .map(|(i, name)| (name.clone(), belief[i]))
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "t_ops" => {
            let a = matrix_inf(&input["A"])?;
            let b = matrix_inf(&input["B"])?;
            let coeffs = f64_list_inf(&input["coeffs"])?;
            let xs = f64_list_inf(&input["x"])?;
            let poly: Vec<f64> = xs
                .iter()
                .map(|x| {
                    coeffs
                        .iter()
                        .enumerate()
                        .map(|(i, c)| c + i as f64 * x)
                        .fold(f64::NEG_INFINITY, f64::max)
                })
                .collect();
            let flat_a: Vec<f64> = a.iter().flatten().cloned().collect();
            let flat_b: Vec<f64> = b.iter().flatten().cloned().collect();
            Ok(serde_json::json!({
                "t_add": json_inf(&flat_a.iter().zip(&flat_b)
                    .map(|(x, y)| x.max(*y)).collect::<Vec<_>>()),
                "t_mul": json_inf(&flat_a.iter().zip(&flat_b)
                    .map(|(x, y)| x + y).collect::<Vec<_>>()),
                "t_matmul": t_matmul(&a, &b).iter().map(|r| json_inf(r))
                    .collect::<Vec<_>>(),
                "t_polyval": json_inf(&poly)}))
        }
        "tree_metrics" => {
            let (order, nodes) = nodes_of(input)?;
            let edges = edges_of(input)?;
            let root = text_of(input, "root")?;
            let mut adj: BTreeMap<String, Vec<String>> =
                order.iter().map(|n| (n.clone(), Vec::new())).collect();
            let mut edge_len: BTreeMap<(String, String), f64> = BTreeMap::new();
            for (a, b) in &edges {
                adj.get_mut(a).unwrap().push(b.clone());
                adj.get_mut(b).unwrap().push(a.clone());
                edge_len.insert((a.clone(), b.clone()), length(nodes[a], nodes[b]));
            }
            let mut dist: BTreeMap<String, f64> = BTreeMap::new();
            dist.insert(root.clone(), 0.0);
            let mut stack = vec![root];
            while let Some(cur) = stack.pop() {
                for nxt in adj[&cur].clone() {
                    if !dist.contains_key(&nxt) {
                        let key = if edge_len.contains_key(&(cur.clone(), nxt.clone())) {
                            (cur.clone(), nxt.clone())
                        } else {
                            (nxt.clone(), cur.clone())
                        };
                        let d = dist[&cur] + edge_len[&key];
                        dist.insert(nxt.clone(), d);
                        stack.push(nxt);
                    }
                }
            }
            let el: serde_json::Map<String, Value> = edge_len
                .iter()
                .map(|((a, b), v)| (format!("{a}|{b}"), serde_json::json!(v)))
                .collect();
            Ok(serde_json::json!({"adj": adj, "edge_len": el, "dist": dist}))
        }
        "bayes" => {
            let prior = f64_list(&input["prior"])?;
            let likelihood = f64_list(&input["likelihood"])?;
            let fp = num(input, "false_positive")?;
            let marginal: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .map(|(p, l)| l * p + fp * (1.0 - p))
                .collect();
            let posterior: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .zip(&marginal)
                .map(|((p, l), m)| if *m > 0.0 { l * p / m } else { 0.0 })
                .collect();
            let entropy: f64 = -posterior
                .iter()
                .map(|p| {
                    let c = p.clamp(1e-12, 1.0);
                    c * c.ln()
                })
                .sum::<f64>();
            let log_vals = f64_list_inf(&input["log_vals"])?;
            let mx = log_vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let unnorm: Vec<f64> = log_vals.iter().map(|v| (v - mx).exp()).collect();
            let total: f64 = unnorm.iter().sum();
            let probs: Vec<f64> = if total > 0.0 {
                unnorm.iter().map(|v| v / total).collect()
            } else {
                vec![0.0; unnorm.len()]
            };
            Ok(serde_json::json!({"marginal": marginal,
                "posterior": posterior, "entropy": entropy,
                "log_to_prob": probs}))
        }
        "tropical_bayes_log" => {
            let prior = f64_list_inf(&input["prior_log"])?;
            let likelihood = f64_list_inf(&input["likelihood_log"])?;
            let fp = if input["false_pos_log"].is_null() {
                f64::NEG_INFINITY
            } else {
                num(input, "false_pos_log")?
            };
            let ll_true: Vec<f64> = prior.iter().zip(&likelihood).map(|(p, l)| p + l).collect();
            // source: ll_false = t_mul(t_add(prior_log, -inf), fp) = prior+fp
            let ll_false: Vec<f64> = prior.iter().map(|p| p + fp).collect();
            let marginal: Vec<f64> = ll_true
                .iter()
                .zip(&ll_false)
                .map(|(a, b)| a.max(*b))
                .collect();
            let posterior: Vec<f64> = ll_true.iter().zip(&marginal).map(|(a, m)| a - m).collect();
            Ok(serde_json::json!({"posterior_log": json_inf(&posterior),
                "marginal_log": json_inf(&marginal)}))
        }
        "propagation" | "hybrid_score" => {
            let (order, nodes) = nodes_of(input)?;
            let edges = edges_of(input)?;
            let root = text_of(input, "root")?;
            if op == "propagation" {
                let mut init = BTreeMap::new();
                if let Some(obj) = input["init_log_belief"].as_object() {
                    for (k, v) in obj {
                        init.insert(
                            k.clone(),
                            if v.is_null() {
                                f64::NEG_INFINITY
                            } else {
                                v.as_f64().unwrap()
                            },
                        );
                    }
                }
                let belief = propagation(&order, &nodes, &edges, &init);
                let out: serde_json::Map<String, Value> = belief
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            if v.is_finite() {
                                serde_json::json!(v)
                            } else {
                                Value::Null
                            },
                        )
                    })
                    .collect();
                return Ok(serde_json::json!({"belief_log": out}));
            }
            let prior = f64_list(&input["prior"])?;
            let likelihood = f64_list(&input["likelihood"])?;
            let fp = num(input, "false_positive")?;
            let marginal: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .map(|(p, l)| l * p + fp * (1.0 - p))
                .collect();
            let posterior: Vec<f64> = prior
                .iter()
                .zip(&likelihood)
                .zip(&marginal)
                .map(|((p, l), m)| if *m > 0.0 { l * p / m } else { 0.0 })
                .collect();
            let entropy: f64 = -posterior
                .iter()
                .map(|p| {
                    let c = p.clamp(1e-12, 1.0);
                    c * c.ln()
                })
                .sum::<f64>();
            let argmax = posterior
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
                .unwrap()
                .0;
            let init_val = if prior.len() == 1 {
                prior[0]
            } else {
                prior[argmax]
            };
            let mut init = BTreeMap::new();
            init.insert(root, init_val.ln());
            let belief_log = propagation(&order, &nodes, &edges, &init);
            let total: f64 = belief_log.values().map(|v| v.exp()).sum();
            let expected_cost: f64 = -belief_log
                .values()
                .map(|v| (v.exp() / total) * v)
                .sum::<f64>();
            let alpha = 0.5;
            let score = alpha * entropy + (1.0 - alpha) * expected_cost;
            let node_scores: serde_json::Map<String, Value> = belief_log
                .iter()
                .map(|(n, v)| {
                    (
                        n.clone(),
                        serde_json::json!(alpha * -posterior[argmax].ln() + (1.0 - alpha) * -v),
                    )
                })
                .collect();
            Ok(serde_json::json!({"score": score,
                "node_scores": node_scores, "entropy": entropy,
                "expected_cost": expected_cost}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "tropical-belief".to_string(),
        codon: "mb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference tropical MAP belief organelle (ALGOS tropical_map_belief.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "t_ops".to_string(),
                description: "t_add/t_mul/t_matmul/t_polyval (null=-inf)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["A", "B"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tree_metrics".to_string(),
                description: "Adjacency, edge lengths, distances".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes", "edges", "root"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "bayes".to_string(),
                description: "Marginal/update/entropy/log_to_prob".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["prior", "likelihood", "false_positive", "log_vals"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tropical_bayes_log".to_string(),
                description: "Tropical Bayes update in log space".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["prior_log", "likelihood_log", "false_pos_log"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "propagation".to_string(),
                description: "Tropical tree propagation".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes", "edges", "root", "init_log_belief"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "hybrid_score".to_string(),
                description: "Hybrid decision score".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes", "edges", "root", "prior", "likelihood", "false_positive"]}),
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
