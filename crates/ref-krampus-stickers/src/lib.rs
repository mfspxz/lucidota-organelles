//! ref-krampus-stickers (codon `st`) — port of remote-migrations/diogenes/ALGOS/krampus_stickers.py (batch10 lane AB). ReadOnly, Proven.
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

/// Wave147: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave147: name the actual JSON shape; missing vs null vs mistyped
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
fn lookalike(c: char) -> bool {
    // Wave111: bidi/invisible lookalikes were accepted as distinct
    // identities (only C0 controls were rejected in places).
    c.is_control() || is_invisible(c)
}
fn canonical_url(target: &str) -> String {
    // Wave111: scheme/host are case-insensitive; the same URL in two
    // cases was extracted twice. Path/query case is preserved.
    // Wave147: host trailing dot and default port are the same
    // identity too (example.com.:443 == example.com for https).
    match target.split_once("://") {
        Some((scheme, rest)) => {
            let scheme = scheme.to_ascii_lowercase();
            let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let authority = &rest[..host_end];
            let (userinfo, hostport) = match authority.rsplit_once('@') {
                Some((u, h)) => (format!("{u}@"), h),
                None => (String::new(), authority),
            };
            let (host, port) = if hostport.starts_with('[') {
                match hostport.find(']') {
                    Some(e) => (&hostport[..=e], hostport[e + 1..].strip_prefix(':')),
                    None => (hostport, None),
                }
            } else {
                match hostport.rsplit_once(':') {
                    Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                        (h, Some(p))
                    }
                    _ => (hostport, None),
                }
            };
            let host = host.to_ascii_lowercase();
            let host = host.strip_suffix('.').unwrap_or(&host);
            let default_port = match scheme.as_str() {
                "http" => Some("80"),
                "https" => Some("443"),
                _ => None,
            };
            let port_part = match port {
                Some(p) if Some(p) != default_port => format!(":{p}"),
                _ => String::new(),
            };
            format!(
                "{scheme}://{userinfo}{host}{port_part}{}",
                &rest[host_end..]
            )
        }
        None => target.to_string(),
    }
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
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
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
            shape(v)
        ))
    })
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
    let v = field(input, key)?;
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 chars")));
    }
    Ok(String::from(s))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "normalize" | "entropy" | "links" => &["text"],
        "sticker_score" => &["value", "full_scale"],
        "river_label" => &["features", "component_kind"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "normalize" => {
            let text = text_of(input, "text")?;
            Ok(
                serde_json::json!({"normalized":text.split_whitespace().collect::<Vec<_>>().join(" "),
   "token_count":text.split_whitespace().count()}),
            )
        }
        "entropy" => {
            let text = text_of(input, "text")?;
            let chars: Vec<char> = text.chars().take(10000).collect();
            // Wave147: HashMap iteration order made the entropy sum
            // vary in last bits between calls; BTreeMap + sorted
            // counts make it deterministic.
            let mut counts = std::collections::BTreeMap::new();
            for c in &chars {
                *counts.entry(*c).or_insert(0usize) += 1;
            }
            let n = chars.len() as f64;
            let h = if n == 0.0 {
                0.0
            } else {
                let mut cs: Vec<usize> = counts.values().copied().collect();
                cs.sort_unstable();
                cs.iter()
                    .map(|&c| {
                        let p = c as f64 / n;
                        -p * p.log2()
                    })
                    .sum::<f64>()
            };
            Ok(serde_json::json!({"entropy":nz(h)}))
        }
        "links" => {
            let text = text_of(input, "text")?;
            let mut links = Vec::new();
            let mut truncated = false;
            let mut seen = std::collections::HashSet::new();
            let mut seen_targets = std::collections::HashSet::new();
            // markdown [anchor](target). Next-']'/next-')' tables keep
            // the scan linear: per-'[' find was O(n^2) on bracket floods.
            let bytes: Vec<char> = text.chars().collect();
            let next_of = |want: char| -> Vec<Option<usize>> {
                let mut table = vec![None; bytes.len() + 1];
                let mut next = None;
                for j in (0..bytes.len()).rev() {
                    table[j] = next;
                    if bytes[j] == want {
                        next = Some(j);
                    }
                }
                table
            };
            let next_close = next_of(']');
            let next_paren = next_of(')');
            let mut i = 0;
            while i < bytes.len() && !truncated {
                if bytes[i] == '[' {
                    if let Some(close) = next_close[i] {
                        if close + 1 < bytes.len() && bytes[close + 1] == '(' {
                            if let Some(end) = next_paren[close + 1] {
                                let anchor: String = bytes[i + 1..close].iter().collect();
                                let target: String = bytes[close + 2..end]
                                    .iter()
                                    .collect::<String>()
                                    .trim()
                                    .to_string();
                                if !target.is_empty()
                                    && !target.contains(char::is_whitespace)
                                    && !anchor.chars().any(lookalike)
                                    && !target.chars().any(lookalike)
                                {
                                    let lower = target.to_ascii_lowercase();
                                    let is_url = lower.starts_with("http://")
                                        || lower.starts_with("https://");
                                    let kind = if is_url { "url" } else { "markdown" };
                                    let target = if is_url {
                                        canonical_url(&target)
                                    } else {
                                        target
                                    };
                                    let key = (kind.to_string(), target.clone(), anchor.clone());
                                    if !seen.contains(&key) {
                                        if links.len() >= 10_000 {
                                            // Wave111: cap silently dropped
                                            // further links; disclose it.
                                            truncated = true;
                                        } else {
                                            seen.insert(key);
                                            seen_targets.insert(target.clone());
                                            links.push(serde_json::json!({"link_kind":kind,"raw_target":target,"anchor_text":anchor,"source":"markdown_link"}));
                                        }
                                    }
                                }
                                i = end;
                            }
                        }
                    }
                }
                i += 1;
            }
            // wikilinks [[target|anchor]]
            let mut rest = text.as_str();
            while !truncated {
                let Some(s) = rest.find("[[") else { break };
                let after = &rest[s + 2..];
                if let Some(e) = after.find("]]") {
                    let inner = &after[..e];
                    let (target, anchor) = match inner.split_once('|') {
                        Some((t, a)) => (
                            t.split('#').next().unwrap_or(t).trim().to_string(),
                            a.trim().to_string(),
                        ),
                        None => {
                            let t = inner.split('#').next().unwrap_or(inner).trim().to_string();
                            (t.clone(), t)
                        }
                    };
                    if !target.is_empty()
                        && !target.chars().any(lookalike)
                        && !anchor.chars().any(lookalike)
                    {
                        let key = ("wikilink".to_string(), target.clone(), anchor.clone());
                        if !seen.contains(&key) {
                            if links.len() >= 10_000 {
                                truncated = true;
                            } else {
                                seen.insert(key);
                                seen_targets.insert(target.clone());
                                links.push(serde_json::json!({"link_kind":"wikilink","raw_target":target,"anchor_text":anchor,"source":"wikilink"}));
                            }
                        }
                    }
                    rest = &after[e + 2..];
                } else {
                    break;
                }
            }
            for tok in
                text.split(|c: char| c.is_whitespace() || matches!(c, '(' | '<' | '"' | '\''))
            {
                if truncated {
                    break;
                }
                let lower = tok.to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    let target =
                        canonical_url(tok.trim_end_matches(['.', ',', ';', ')', '"', '\'', '>']));
                    let host = target.split("://").nth(1).unwrap_or("");
                    let already = seen_targets.contains(&target);
                    if !host.is_empty()
                        && !host.starts_with(['/', '.', '?', '#'])
                        && !target.chars().any(lookalike)
                        && !already
                    {
                        let key = ("url".to_string(), target.clone(), target.clone());
                        if !seen.contains(&key) {
                            if links.len() >= 10_000 {
                                truncated = true;
                            } else {
                                seen.insert(key);
                                seen_targets.insert(target.clone());
                                links.push(
                                    serde_json::json!({"link_kind":"url","raw_target":target,
      "anchor_text":target.chars().take(240).collect::<String>(),"source":"bare_url"}),
                                );
                            }
                        }
                    }
                }
            }
            Ok(serde_json::json!({"links":links,"truncated":truncated}))
        }
        "sticker_score" => {
            let v = num(input, "value")?;
            let fs = num(input, "full_scale")?;
            if fs <= 0.0 {
                return Err(err("full_scale must be > 0"));
            }
            Ok(serde_json::json!({"score":((v/fs)*10000.0).round().clamp(0.0,10000.0)as i64}))
        }
        "river_label" => {
            // Optional first: mistyped/padded/oversized component_kind
            // was masked by malformed features.
            let kind = match input.get("component_kind") {
                None => "".to_string(),
                Some(v) => v.as_str().map(String::from).ok_or_else(|| {
                    err(format!("component_kind must be a string, got {}", shape(v)))
                })?,
            };
            if kind.trim() != kind.as_str() {
                return Err(err("component_kind must be unpadded"));
            }
            if kind.chars().count() > 4096 || kind.chars().any(lookalike) {
                return Err(err("component_kind exceeds 4096 chars or has controls"));
            }
            let features_v = field(input, "features")?;
            let f = features_v.as_object().ok_or_else(|| {
                err(format!(
                    "features must be an object, got {}",
                    shape(features_v)
                ))
            })?;
            for k in f.keys() {
                if ![
                    "telemetry_manic_velocity",
                    "telemetry_protocol_discipline",
                    "telemetry_agent_symmetry_ratio",
                    "telemetry_collaborative_terms",
                    "telemetry_command_terms",
                    "rainmaker_corporate_grit_tension",
                    "rainmaker_countdown_density",
                    "rainmaker_asset_structuring_weight",
                    "resilience_resource_exhaustion_metric",
                    "resilience_bureaucratic_weaponization_index",
                    "resilience_swarm_orchestration_density",
                    "goal_signal",
                    "friction_signal",
                    "identity_signal",
                ]
                .contains(&k.as_str())
                {
                    return Err(err(format!("unknown feature {}", echo(k))));
                }
            }
            for k in [
                "telemetry_manic_velocity",
                "telemetry_protocol_discipline",
                "telemetry_agent_symmetry_ratio",
                "telemetry_collaborative_terms",
                "telemetry_command_terms",
                "rainmaker_corporate_grit_tension",
                "rainmaker_countdown_density",
                "rainmaker_asset_structuring_weight",
                "resilience_resource_exhaustion_metric",
                "resilience_bureaucratic_weaponization_index",
                "resilience_swarm_orchestration_density",
                "goal_signal",
                "friction_signal",
                "identity_signal",
            ] {
                if let Some(v) = f.get(k) {
                    if exact(v).filter(|x| x.is_finite()).is_none() {
                        return Err(err(format!(
                            "feature {k} must be a finite number (integers within 2^53), got {}",
                            shape(v)
                        )));
                    }
                }
            }
            let g = |k: &str| f.get(k).and_then(exact).unwrap_or(0.0);
            let kind = kind.as_str();
            let label = if g("telemetry_manic_velocity") > 2.0 {
                "rapidthink_velocity"
            } else if g("telemetry_protocol_discipline") > 4.0 {
                "subtle_knife_discipline"
            } else if (0.65..=1.6).contains(&g("telemetry_agent_symmetry_ratio"))
                && g("telemetry_collaborative_terms") + g("telemetry_command_terms") >= 6.0
            {
                "cybernetic_merge"
            } else if g("rainmaker_corporate_grit_tension") > 0.02 {
                "rainmaker_corporate_grit"
            } else if g("rainmaker_countdown_density") > 0.02
                || g("rainmaker_asset_structuring_weight") > 0.04
            {
                "rainmaker_package_mode"
            } else if g("resilience_resource_exhaustion_metric") > 0.02 {
                "resource_exhaustion_signal"
            } else if g("resilience_bureaucratic_weaponization_index") > 0.02 {
                "paladin_protocol"
            } else if g("resilience_swarm_orchestration_density") > 0.04 {
                "god_mode_sprint"
            } else if g("goal_signal") > 0.0 {
                "goal_or_todo"
            } else if matches!(
                kind,
                "python_function"
                    | "python_method"
                    | "python_class"
                    | "code_symbol"
                    | "markdown_code_block"
                    | "code_chunk"
            ) {
                "algorithm_or_tool"
            } else if g("friction_signal") > 0.0 {
                "friction_or_bug"
            } else if g("identity_signal") >= 2.0 {
                "identity_rich"
            } else if kind.starts_with("markdown")
                || matches!(kind, "text_chunk" | "document_chunk")
            {
                "institutional_memory"
            } else {
                "archive_component"
            };
            Ok(serde_json::json!({"label":label}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "krampus-stickers".to_string(),
        codon: "st".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference krampus stickers text feature kernels (krampus_stickers.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "normalize".to_string(),
                description: "Whitespace normalize + token count; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "entropy".to_string(),
                description: "Shannon entropy over chars; entropy first 10000 chars deterministic".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "links".to_string(),
                description: "Markdown/wikilink/bare-url extraction; canonical URL host (case, trailing dot, default port)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sticker_score".to_string(),
                description: "Score value/full_scale to 0..10000; full_scale > 0 exclusive; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["value","full_scale"],"properties":{"value":{"type":"number"},"full_scale":{"type":"number","minimum":0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "river_label".to_string(),
                description: "Heuristic river label from features; component_kind default empty; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["features"],"properties":{"features":{"type":"object","additionalProperties":false,"properties":{"telemetry_manic_velocity":{"type":"number"},"telemetry_protocol_discipline":{"type":"number"},"telemetry_agent_symmetry_ratio":{"type":"number"},"telemetry_collaborative_terms":{"type":"number"},"telemetry_command_terms":{"type":"number"},"rainmaker_corporate_grit_tension":{"type":"number"},"rainmaker_countdown_density":{"type":"number"},"rainmaker_asset_structuring_weight":{"type":"number"},"resilience_resource_exhaustion_metric":{"type":"number"},"resilience_bureaucratic_weaponization_index":{"type":"number"},"resilience_swarm_orchestration_density":{"type":"number"},"goal_signal":{"type":"number"},"friction_signal":{"type":"number"},"identity_signal":{"type":"number"}}},"component_kind":{"type":"string","maxLength":4096,"default":""}}}),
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
