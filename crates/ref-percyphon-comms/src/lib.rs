//! ref-percyphon-comms (codon `pc`) — exact port of
//! remote-migrations/diogenes/ALGOS/percyphon_comms_filter.py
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

/// Wave150: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave150: name the actual JSON shape; missing vs null vs mistyped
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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

type SignalClass = (
    &'static str,
    &'static [(&'static str, &'static [&'static str])],
);
const SIGNALS: [SignalClass; 5] = [
    (
        "vpn",
        &[
            (
                "vpn_protocol",
                &["wireguard", "openvpn", "ikev2", "ipsec tunnel", "l2tp"],
            ),
            (
                "vpn_service_named",
                &[
                    "nordvpn",
                    "expressvpn",
                    "mullvad",
                    "protonvpn",
                    "surfshark",
                    "cyberghost",
                    "pia vpn",
                    "private internet access",
                ],
            ),
            ("vpn_generic", &["vpn", "virtual private network"]),
            (
                "vpn_exit_node",
                &["exit node", "vpn exit", "vpn gateway", "vpn server"],
            ),
            ("vpn_tunnel", &["vpn tunnel", "tunneled", "tunnel endpoint"]),
            ("kill_switch", &["kill switch", "vpn kill"]),
            ("split_tunneling", &["split tunneling", "split-tunnel"]),
        ],
    ),
    (
        "proxy",
        &[
            ("socks5_proxy", &["socks5", "socks 5"]),
            ("socks_proxy", &["socks proxy", "socks4"]),
            (
                "http_proxy",
                &[
                    "http_proxy",
                    "https_proxy",
                    "http proxy",
                    "https proxy",
                    "proxy server",
                    "proxy port",
                ],
            ),
            (
                "reverse_proxy",
                &["reverse proxy", "nginx proxy", "haproxy"],
            ),
            ("transparent_proxy", &["transparent proxy", "tproxy"]),
            ("squid_proxy", &["squid", "proxy_pass"]),
            ("proxy_generic", &["proxy", "proxied", "proxying"]),
            (
                "rotating_proxy",
                &["rotating proxy", "ip rotation", "proxy pool"],
            ),
        ],
    ),
    (
        "burn_phone",
        &[
            (
                "burner_explicit",
                &[
                    "burner phone",
                    "burn phone",
                    "throwaway phone",
                    "disposable phone",
                    "prepaid burner",
                ],
            ),
            (
                "prepaid_sim",
                &[
                    "prepaid sim",
                    "prepaid card",
                    "prepaid number",
                    "pay-as-you-go",
                    "pay as you go",
                    "no-contract phone",
                ],
            ),
            (
                "temporary_number",
                &[
                    "temp number",
                    "temporary number",
                    "disposable number",
                    "virtual number",
                    "one-time number",
                ],
            ),
            (
                "second_number_app",
                &[
                    "google voice",
                    "textnow",
                    "burner app",
                    "hushed",
                    "talkatone",
                    "line2",
                    "grasshopper",
                ],
            ),
            ("sim_swap", &["sim swap", "sim replacement", "sim change"]),
            ("imei_change", &["imei", "device identifier", "phone swap"]),
        ],
    ),
    (
        "identity_change",
        &[
            (
                "alias_creation",
                &[
                    "new alias",
                    "create alias",
                    "alternate identity",
                    "fake name",
                    "false name",
                    "assumed name",
                ],
            ),
            (
                "fake_id",
                &[
                    "fake id",
                    "forged id",
                    "counterfeit id",
                    "false document",
                    "forged document",
                ],
            ),
            (
                "name_change",
                &["name change", "changed name", "new name", "rename"],
            ),
            (
                "new_identity",
                &[
                    "new identity",
                    "fresh identity",
                    "clean identity",
                    "identity change",
                    "identity switch",
                ],
            ),
            (
                "persona_switch",
                &[
                    "persona",
                    "sock puppet",
                    "sockpuppet",
                    "alt account",
                    "alternate account",
                    "throwaway account",
                ],
            ),
            (
                "dox_evasion",
                &["doxxing evasion", "dox proof", "anti-dox", "go dark"],
            ),
            (
                "legend_building",
                &["legend", "backstory", "cover story", "cover identity"],
            ),
        ],
    ),
    (
        "anonymous_relay",
        &[
            (
                "tor_network",
                &[
                    "tor browser",
                    "tor network",
                    "onion routing",
                    ".onion",
                    "tails os",
                    "tails linux",
                ],
            ),
            ("i2p_network", &["i2p", "invisible internet project"]),
            (
                "mixnet",
                &["mixnet", "mix network", "nym network", "loopix"],
            ),
            (
                "email_relay",
                &[
                    "anonymous email",
                    "temp email",
                    "throwaway email",
                    "guerrillamail",
                    "mailinator",
                    "10minutemail",
                    "email relay",
                    "email alias",
                ],
            ),
            (
                "anonymous_remailer",
                &["remailer", "anon mailer", "cypherpunk remailer"],
            ),
            (
                "zero_knowledge",
                &["zero knowledge", "zero-knowledge", "zk proof"],
            ),
            (
                "encrypted_messaging",
                &[
                    "signal app",
                    "wickr",
                    "briar",
                    "session messenger",
                    "element.io",
                    "matrix protocol",
                ],
            ),
            (
                "relay_generic",
                &["anonymous relay", "anon relay", "relay node"],
            ),
        ],
    ),
];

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
fn clean_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s
}

fn invisible(c: char) -> bool {
    is_invisible(c)
}
fn clean_identity(s: &str) -> bool {
    clean_str(s) && s.chars().count() <= 4096 && !s.chars().any(invisible)
}
// Borrowed total-size budget over a passthrough row (keys + string values,
// iterative so nesting depth cannot recurse): extra fields are pinned
// passthrough-ignored and slots only counted, but size was unbudgeted.
fn row_budget(row: &Value) -> Result<(), OrganelleError> {
    let mut total = 0usize;
    // Element budget too: millions of nested non-string values were
    // traversed with a zero char total.
    let mut elements = 0usize;
    let mut stack: Vec<&Value> = vec![row];
    while let Some(v) = stack.pop() {
        elements += 1;
        if elements > 1_000_000 {
            return Err(err("row total elements exceeds 1000000"));
        }
        match v {
            Value::String(t) => total = total.saturating_add(t.chars().count()),
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => {
                for (k, val) in o {
                    total = total.saturating_add(k.chars().count());
                    stack.push(val);
                }
            }
            _ => {}
        }
        if total > 1_000_000 {
            return Err(err("row total chars exceeds 1000000"));
        }
    }
    Ok(())
}

fn check_text(text: &str) -> Result<(), OrganelleError> {
    if text.chars().count() > 1_000_000 {
        return Err(err("text exceeds 1000000 chars"));
    }
    Ok(())
}
fn match_signals(text_lower: &str, defs: &[(&str, &[&str])]) -> Vec<String> {
    let mut matched = Vec::new();
    for (label, keywords) in defs {
        if keywords.iter().any(|kw| text_lower.contains(kw)) {
            matched.push(label.to_string());
        }
    }
    matched
}
fn bps(n: usize) -> i64 {
    match n {
        0 => 0,
        1 => 10,
        2 => 50,
        3 => 69,
        _ => 150,
    }
}
fn classify(text: &str) -> Value {
    // Wave150: extended invisibles split keywords (v<VS>pn) and
    // evaded the filter whole; strip them before matching.
    let t: String = text
        .to_lowercase()
        .chars()
        .filter(|c| !is_invisible(*c))
        .collect();
    let mut best_class = "none";
    let mut best_hits: Vec<String> = Vec::new();
    for (cls, defs) in SIGNALS {
        let hits = match_signals(&t, defs);
        if hits.len() > best_hits.len() {
            best_class = cls;
            best_hits = hits;
        }
    }
    serde_json::json!({"pattern_class": best_class,
        "confidence_bps": bps(best_hits.len()), "signals": best_hits})
}
fn grapheme_take(s: &str, n: usize) -> String {
    // Char truncation split combining sequences / ZWJ emoji / flags.
    let mut out = String::new();
    let mut clusters = 0usize;
    let mut prev_zwj = false;
    let mut ri_run = 0usize;
    for c in s.chars() {
        let cp = c as u32;
        let extend = matches!(cp, 0x300..=0x36f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff
            | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f
            | 0x1f3fb..=0x1f3ff | 0xe0100..=0xe01ef)
            || c == '\u{200d}';
        let ri = (0x1f1e6..=0x1f1ff).contains(&cp);
        let joins = extend || prev_zwj || (ri && ri_run % 2 == 1);
        if !joins {
            if clusters == n {
                break;
            }
            clusters += 1;
        }
        out.push(c);
        prev_zwj = c == '\u{200d}';
        ri_run = if ri { ri_run + 1 } else { 0 };
    }
    out
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "classify" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            check_text(&text)?;
            Ok(classify(&text))
        }
        "batch" => {
            check_fields(input, &["texts"])?;
            // Borrowed shape caps before cloning/classifying any text.
            let texts_v = field(input, "texts")?;
            let arr = texts_v.as_array().ok_or_else(|| {
                err(format!(
                    "texts must be a string array, got {}",
                    shape(texts_v)
                ))
            })?;
            if arr.len() > 100_000 {
                return Err(err("texts exceeds 100000"));
            }
            let total: usize = arr
                .iter()
                .map(|t| t.as_str().map_or(0, |t| t.chars().count()))
                .sum();
            if total > 1_000_000 {
                return Err(err("batch text exceeds 1000000 chars total"));
            }
            let mut results = Vec::with_capacity(arr.len());
            for (i, t) in arr.iter().enumerate() {
                let t = t
                    .as_str()
                    .ok_or_else(|| err(format!("texts[{i}] must be a string, got {}", shape(t))))?;
                results.push(classify(t));
            }
            Ok(serde_json::json!({"results": results}))
        }
        "enrich" => {
            check_fields(input, &["row", "text"])?;
            let text = text_of(input, "text")?;
            check_text(&text)?;
            let row = field(input, "row")?;
            row_budget(row)?;
            // Wave14: a missing/non-object row used to enrich to all-null
            // fields with slot_count 0. Require the copied fields present
            // and correctly typed; persona/alias may be explicit null.
            let obj = row
                .as_object()
                .ok_or_else(|| err(format!("row must be an object, got {}", shape(row))))?;
            for k in ["vuuid", "name", "ternary_state", "authority"] {
                match obj.get(k) {
                    None => return Err(err(format!("row.{k}: missing required field"))),
                    Some(v) if v.as_str().is_some_and(clean_identity) => {}
                    Some(v) => {
                        return Err(err(format!(
                            "row.{k} must be a non-blank unpadded string, got {}",
                            shape(v)
                        )))
                    }
                }
            }
            for k in ["persona", "alias"] {
                match obj.get(k) {
                    None => return Err(err(format!("row.{k}: missing required field"))),
                    Some(Value::Null) => {}
                    Some(v) if v.as_str().is_some_and(clean_identity) => {}
                    Some(v) => {
                        return Err(err(format!(
                            "row.{k} must be a non-blank unpadded string or null, got {}",
                            shape(v)
                        )))
                    }
                }
            }
            match obj.get("relevance_confidence_bps") {
                None => return Err(err("row.relevance_confidence_bps: missing required field")),
                Some(v) if v.as_i64().is_some_and(|n| (0..=10_000).contains(&n)) => {}
                Some(v) => {
                    return Err(err(format!(
                        "row.relevance_confidence_bps must be an integer in [0, 10000], got {}",
                        shape(v)
                    )))
                }
            }
            match obj.get("seed") {
                None => return Err(err("row.seed: missing required field")),
                Some(v) if v.as_i64().is_some() || v.as_str().is_some_and(clean_identity) => {}
                Some(v) => {
                    return Err(err(format!(
                        "row.seed must be an integer or non-blank unpadded string, got {}",
                        shape(v)
                    )))
                }
            }
            match obj.get("slots") {
                None => return Err(err("row.slots: missing required field")),
                Some(v) => match v.as_array() {
                    Some(a) if a.len() <= 100_000 => {}
                    Some(_) => return Err(err("row.slots exceeds 100000")),
                    None => {
                        return Err(err(format!("row.slots must be an array, got {}", shape(v))))
                    }
                },
            }
            let snippet: String = grapheme_take(&text, 200);
            Ok(serde_json::json!({
                "vuuid": row["vuuid"], "name": row["name"],
                "persona": row["persona"], "alias": row["alias"],
                "ternary_state": row["ternary_state"],
                "relevance_confidence_bps": row["relevance_confidence_bps"],
                "seed": row["seed"], "authority": row["authority"],
                "slot_count": row["slots"].as_array().map_or(0, |a| a.len()),
                "comms_classification": classify(&text),
                "enriched_text_snippet": snippet,
                "mutation_class": "read_only",
                "schema": "lucidota.percyphon.comms_filter.v1"}))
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
        name: "percyphon-comms".to_string(),
        codon: "pc".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Percyphon comms filter organelle (ALGOS percyphon_comms_filter.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "classify".to_string(),
                description: "Classify comms pattern in text; text capped 1000000 chars; extended invisibles stripped before matching".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "batch".to_string(),
                description: "Classify batch of texts; texts capped 100000 entries 1000000 chars total; extended invisibles stripped before matching".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["texts"],"properties":{"texts":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":1000000}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "enrich".to_string(),
                description: "Enrich supplied villager row with classification; row identity fields non-blank unpadded <=4096 no invisible/control; persona alias string or null; relevance_confidence_bps integer in [0, 10000]; slots capped 100000; snippet 200 grapheme clusters; text capped 1000000 chars".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["row","text"],"properties":{"row":{"type":"object","required":["vuuid","name","persona","alias","ternary_state","relevance_confidence_bps","seed","authority","slots"],"properties":{"vuuid":{"type":"string","maxLength":4096},"name":{"type":"string","maxLength":4096},"persona":{"maxLength":4096},"alias":{"maxLength":4096},"ternary_state":{"type":"string","maxLength":4096},"relevance_confidence_bps":{"type":"integer","minimum":0,"maximum":10000},"seed":{},"authority":{"type":"string","maxLength":4096},"slots":{"type":"array","maxItems":100000}}},"text":{"type":"string","maxLength":1000000}}}),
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
