//! ref-voronoi (codon `vo`) — exact port of
//! remote-migrations/diogenes/ALGOS/voronoi_partition.py
//! (batch4 lane Q). ReadOnly, Proven.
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

/// Wave99: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            // Integers beyond 2^53 round through f64; distinct values
            // looked identical. Reject (wave65, as ssim/auc/gini).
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

pub fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn checked_distance(a: (f64, f64), b: (f64, f64)) -> Result<f64, OrganelleError> {
    let d = distance(a, b);
    if d.is_finite() {
        Ok(d)
    } else {
        Err(err("distance overflow"))
    }
}
fn points(v: &Value) -> Result<Vec<(f64, f64)>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("points array required"))?;
    if a.len() > 100_000 {
        return Err(err("points/seeds capped at 100000"));
    }
    a.iter().map(point).collect()
}
pub fn nearest(p: (f64, f64), seeds: &[(f64, f64)]) -> Result<usize, OrganelleError> {
    if seeds.is_empty() {
        return Err(err("seeds required"));
    }
    // Compare raw distances: one seed's overflow (inf) must not abort
    // the query when another seed is finite. Reject only if the best
    // distance itself overflowed.
    let mut best = 0usize;
    let mut best_d = distance(p, seeds[0]);
    for (i, seed) in seeds.iter().enumerate().skip(1) {
        let d = distance(p, *seed);
        if d < best_d {
            best = i;
            best_d = d;
        }
    }
    if best_d.is_finite() {
        Ok(best)
    } else {
        Err(err("distance overflow"))
    }
}
fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "distance" => {
            check_keys(input, &["a", "b"])?;
            Ok(serde_json::json!({"distance":
            checked_distance(point(&input["a"])?, point(&input["b"])?)?}))
        }
        "nearest" => {
            check_keys(input, &["point", "seeds"])?;
            let seeds = points(&input["seeds"])?;
            let i = nearest(point(&input["point"])?, &seeds)?;
            Ok(serde_json::json!({"seed_index": i,
                "distance": checked_distance(point(&input["point"])?, seeds[i])?}))
        }
        "assign" => {
            check_keys(input, &["points", "seeds"])?;
            let seeds = points(&input["seeds"])?;
            let pts = points(&input["points"])?;
            // Work budget (wave65, ref-lof precedent): each array is
            // capped at 100000, but assign is O(points*seeds).
            if pts
                .len()
                .checked_mul(seeds.len())
                .is_none_or(|n| n > 16_000_000)
            {
                return Err(err(
                    "assign: work budget points*seeds at most 16000000 exceeded",
                ));
            }
            if seeds.is_empty() && !pts.is_empty() {
                return Err(err("seeds required"));
            }
            let mut regions: Vec<Vec<Value>> = vec![Vec::new(); seeds.len()];
            for p in &pts {
                regions[nearest(*p, &seeds)?].push(serde_json::json!([p.0, p.1]));
            }
            let counts: Vec<usize> = regions.iter().map(|r| r.len()).collect();
            let regions_obj: serde_json::Map<String, Value> = regions
                .into_iter()
                .enumerate()
                .map(|(i, r)| (i.to_string(), Value::Array(r)))
                .collect();
            Ok(serde_json::json!({"regions": regions_obj, "counts": counts,
                "n_points": pts.len(), "n_seeds": seeds.len()}))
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
        name: "voronoi".to_string(),
        codon: "vo".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Voronoi assignment organelle (ALGOS voronoi_partition.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "distance".to_string(),
                description: "Euclidean distance between two points".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"b":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "nearest".to_string(),
                description: "Index of nearest seed (ties by index)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["point","seeds"],"properties":{"point":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},"seeds":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "assign".to_string(),
                description: "Group points by nearest seed index".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","seeds"],"properties":{"points":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"seeds":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}}),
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
