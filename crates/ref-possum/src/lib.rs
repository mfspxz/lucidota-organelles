//! ref-possum (codon `po`) — exact port of
//! remote-migrations/diogenes/ALGOS/possum_filter.py
//! (batch5 lane R). ReadOnly, Proven.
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

/// Wave136: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave136: name the actual JSON shape; non-object inputs and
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
/// Wave136: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_named(input, key, key)
}
#[allow(dead_code)]
fn field_named<'a>(input: &'a Value, key: &str, name: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{name}: missing required field")))
}
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            // Wave136: integers beyond 2^53 round through f64 (possum
            // f64_list lacked this guard); reject rather than accept
            // the rounded value.
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "{name}[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
fn point(v: &Value, name: &str) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v, name)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required, got {}", shape(v))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

pub fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lon1) = (a.0.to_radians(), a.1.to_radians());
    let (lat2, lon2) = (b.0.to_radians(), b.1.to_radians());
    let (dlat, dlon) = (lat2 - lat1, lon2 - lon1);
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * 6_371_000.0 * h.sqrt().min(1.0).asin()
}
#[derive(Clone)]
struct Entity {
    id: String,
    lat: f64,
    lon: f64,
    category: String,
    score: f64,
    address_signature: String,
    sig: String,
    cat_norm: String,
}
fn signature(e: &Entity) -> String {
    let s = if e.address_signature.is_empty() {
        &e.category
    } else {
        &e.address_signature
    };
    s.trim().to_lowercase()
}
fn lat_lon(lat: f64, lon: f64) -> Result<(f64, f64), OrganelleError> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(err("lat must be in [-90, 90], lon in [-180, 180]"));
    }
    Ok((lat, lon))
}
fn opt_str(e: &Value, key: &str) -> Result<String, OrganelleError> {
    match e.get(key) {
        None => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(v) => Err(err(format!("{key}: expected string, got {}", shape(v)))),
    }
}
/// Wave100: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "haversine" => {
            check_fields(input, &["a", "b"], "input")?;
            let a = point(field(input, "a")?, "a")?;
            let b = point(field(input, "b")?, "b")?;
            Ok(serde_json::json!({"distance_m":
                haversine_m(lat_lon(a.0, a.1)?, lat_lon(b.0, b.1)?)}))
        }
        "filter" => {
            check_fields(input, &["entities", "delta_m", "sort_by_score"], "input")?;
            let delta = num_or(input, "delta_m", 75.0)?;
            if delta < 0.0 {
                return Err(err("delta_m must be non-negative"));
            }
            // Optionals before entities: a mistyped sort_by_score
            // must not be masked by entity errors (wave67).
            let sort_by_score = match input.get("sort_by_score") {
                None => true,
                Some(Value::Bool(b)) => *b,
                Some(v) => {
                    return Err(err(format!(
                        "sort_by_score: expected boolean, got {}",
                        shape(v)
                    )))
                }
            };
            let raw_entities = field(input, "entities")?.as_array().ok_or_else(|| {
                err(format!(
                    "entities: expected array, got {}",
                    shape(&input["entities"])
                ))
            })?;
            if raw_entities.len() > 100_000 {
                return Err(err("entities exceeds 100000"));
            }
            let mut entities: Vec<Entity> = Vec::new();
            // Wave100: total entity text budget; per-entity category/
            // address strings were unbounded and cloned/lowercased.
            let mut total_text = 0usize;
            let mut seen_ids = std::collections::HashSet::new();
            for (ei, e) in raw_entities.iter().enumerate() {
                check_fields(
                    e,
                    &["id", "lat", "lon", "category", "score", "address_signature"],
                    "entity",
                )?;
                let id = match e.get("id") {
                    None => return Err(err(format!("entities[{ei}].id: missing required field"))),
                    Some(v) => v
                        .as_str()
                        .filter(|s| canonical_id(s))
                        .ok_or_else(|| {
                            err(format!(
                                "entities[{ei}].id: expected canonical identity string, got {}",
                                shape(v)
                            ))
                        })?
                        .to_string(),
                };
                if !seen_ids.insert(id.clone()) {
                    return Err(err("duplicate entity id"));
                }
                let (lat, lon) = lat_lon(
                    num(e, "lat").map_err(|x| err(format!("entities[{ei}]: {}", x.message)))?,
                    num(e, "lon").map_err(|x| err(format!("entities[{ei}]: {}", x.message)))?,
                )?;
                let mut ent = Entity {
                    id,
                    lat,
                    lon,
                    category: opt_str(e, "category")?,
                    score: num_or(e, "score", 0.0)?,
                    address_signature: opt_str(e, "address_signature")?,
                    sig: String::new(),
                    cat_norm: String::new(),
                };
                total_text = total_text.saturating_add(
                    ent.id.len() + ent.category.len() + ent.address_signature.len(),
                );
                if total_text > 10_000_000 {
                    return Err(err("entities total text capped at 10000000 bytes"));
                }
                ent.sig = signature(&ent);
                ent.cat_norm = ent.category.trim().to_lowercase();
                entities.push(ent);
            }
            let n_in = entities.len();
            if sort_by_score {
                entities
                    .sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap().then(a.id.cmp(&b.id)));
            }
            let mut selected: Vec<Entity> = Vec::new();
            // Pairwise suppression is quadratic; cap the pair work
            // so the 100000 entity cap cannot demand ~5e9 checks.
            let mut pairs: u64 = 0;
            for cand in entities {
                pairs += selected.len() as u64;
                if pairs > 10_000_000 {
                    return Err(err("filter pair work budget exceeded"));
                }
                let keep = !selected.iter().any(|ex| {
                    // Empty signature/category never matches: two
                    // uncategorised entities are not duplicates.
                    ((!cand.sig.is_empty() && cand.sig == ex.sig)
                        || (!cand.cat_norm.is_empty() && cand.cat_norm == ex.cat_norm))
                        && haversine_m((cand.lat, cand.lon), (ex.lat, ex.lon)) <= delta
                });
                if keep {
                    selected.push(cand);
                }
            }
            Ok(
                serde_json::json!({"kept_ids": selected.iter().map(|e| &e.id).collect::<Vec<_>>(),
                "n_in": n_in, "n_kept": selected.len()}),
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
        name: "possum".to_string(),
        codon: "po".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference possum diversity filter organelle (ALGOS possum_filter.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "haversine".to_string(),
                description: "Haversine distance in metres".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2,"description":"[lat, lon] finite, lat in [-90,90], lon in [-180,180], integers within 2^53 exact range (handler-enforced)"},"b":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2,"description":"[lat, lon] finite, lat in [-90,90], lon in [-180,180], integers within 2^53 exact range (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "filter".to_string(),
                description: "Suppress near-duplicate entities within delta_m".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["entities"],"properties":{"entities":{"type":"array","maxItems":100000,"description":"unique canonical entity ids, total id/category/address text at most 10000000 bytes, pair-work budget 10000000 (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["id","lat","lon"],"properties":{"id":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity: non-blank unpadded, no control/invisible (handler-enforced)"},"lat":{"type":"number","minimum":-90,"maximum":90},"lon":{"type":"number","minimum":-180,"maximum":180},"category":{"type":"string","maxLength":10000000,"default":""},"score":{"type":"number","default":0,"description":"finite, integers within 2^53 exact range (handler-enforced)"},"address_signature":{"type":"string","maxLength":10000000,"default":""}}}},"delta_m":{"type":"number","minimum":0,"default":75.0,"description":"finite non-negative, integers within 2^53 exact range (handler-enforced)"},"sort_by_score":{"type":"boolean","default":true}}}),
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
