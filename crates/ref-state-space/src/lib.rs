//! ref-state-space (codon `sd`) — exact port of
//! remote-migrations/diogenes/ALGOS/state_space_duality.py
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

fn seq3(v: &Value) -> Result<Vec<Vec<Vec<f64>>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("array of matrices required"))?
        .iter()
        .map(matrix)
        .collect()
}
fn semiseparable(
    a_seq: &[Vec<Vec<f64>>],
    b_seq: &[Vec<Vec<f64>>],
    c_seq: &[Vec<Vec<f64>>],
) -> Vec<Vec<f64>> {
    let t = a_seq.len();
    let state_dim = a_seq.first().map_or(0, |a| a.len());
    let mut m = vec![vec![0.0; t]; t];
    for i in 0..t {
        for j in 0..=i {
            let mut p: Vec<Vec<f64>> = (0..state_dim)
                .map(|r| {
                    (0..state_dim)
                        .map(|c| if r == c { 1.0 } else { 0.0 })
                        .collect()
                })
                .collect();
            for ak in a_seq.iter().take(i + 1).skip(j + 1) {
                p = matmul(ak, &p);
            }
            // (C_i @ P @ B_j).squeeze(): C (1,state), B (state,1)
            let cp = matmul(&c_seq[i], &p);
            m[i][j] = matmul(&cp, &b_seq[j])[0][0];
        }
    }
    m
}
fn sequential(input: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let x_seq = matrix(&input["x_seq"])?;
    let a = matrix(&input["A"])?;
    let b = matrix(&input["B"])?;
    let c = matrix(&input["C"])?;
    let mut h = if input.get("h0").is_some() {
        f64_list(&input["h0"])?
    } else {
        vec![0.0; a.len()]
    };
    let mut out = Vec::new();
    for x in &x_seq {
        let ah = matvec(&a, &h);
        let bx = matvec(&b, x);
        h = ah.iter().zip(&bx).map(|(u, v)| u + v).collect();
        out.push(matvec(&c, &h));
    }
    Ok(out)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "step" => {
            let h = f64_list(&input["h"])?;
            let x = f64_list(&input["x"])?;
            let ah = matvec(&matrix(&input["A"])?, &h);
            let bx = matvec(&matrix(&input["B"])?, &x);
            let h_new: Vec<f64> = ah.iter().zip(&bx).map(|(u, v)| u + v).collect();
            Ok(serde_json::json!({"h_new": h_new,
                "y": matvec(&matrix(&input["C"])?, &h_new)}))
        }
        "sequential" => Ok(serde_json::json!({"Y": sequential(input)?})),
        "semiseparable" => Ok(serde_json::json!({"M": semiseparable(
            &seq3(&input["A_seq"])?, &seq3(&input["B_seq"])?,
            &seq3(&input["C_seq"])?)})),
        "parallel" => {
            let m = semiseparable(
                &seq3(&input["A_seq"])?,
                &seq3(&input["B_seq"])?,
                &seq3(&input["C_seq"])?,
            );
            Ok(serde_json::json!({"Y": matmul(&m, &matrix(&input["x_seq"])?)}))
        }
        "verify_duality" => {
            let y_seq = sequential(input)?;
            let x_seq = matrix(&input["x_seq"])?;
            let t = x_seq.len();
            let a_seq = vec![matrix(&input["A"])?; t];
            let b_seq = vec![matrix(&input["B"])?; t];
            let c_seq = vec![matrix(&input["C"])?; t];
            let y_par = matmul(&semiseparable(&a_seq, &b_seq, &c_seq), &x_seq);
            let max_err = y_seq
                .iter()
                .zip(&y_par)
                .flat_map(|(a, b)| a.iter().zip(b).map(|(u, v)| (u - v).abs()))
                .fold(0.0, f64::max);
            Ok(serde_json::json!({"Y_seq": y_seq, "Y_par": y_par,
                "max_err": max_err,
                "passed": max_err < num_or(input, "tol", 1e-9)?}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "state-space".to_string(),
        codon: "sd".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference state-space duality organelle (ALGOS state_space_duality.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "step".to_string(),
                description: "SSM step h,y".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["h", "x", "A", "B", "C"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sequential".to_string(),
                description: "Sequential SSM outputs".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x_seq", "A", "B", "C"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "semiseparable".to_string(),
                description: "Semiseparable matrix M".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["A_seq", "B_seq", "C_seq"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "parallel".to_string(),
                description: "Parallel form M@x_seq".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x_seq", "A_seq", "B_seq", "C_seq"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "verify_duality".to_string(),
                description: "Sequential vs parallel, explicit matrices".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x_seq", "A", "B", "C"]}),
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
