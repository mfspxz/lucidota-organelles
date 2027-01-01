//! ref-gliner-fallback (codon `gl`) — port of ALGOS/gliner_zero_shot_extractor.py exact port (batch9)
//! (batch9 lane AA). ReadOnly, Proven.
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

/// Wave149: extended invisible set (variation selectors incl.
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
/// Wave149: name the actual JSON shape; missing vs null vs mistyped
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const DEFAULT_LABELS: [&str; 20] = [
    "Operator",
    "Rainmaker",
    "Paladin / God-Mode",
    "Psyche / State-Collapse",
    "Forensic Shield",
    "Infinite Sink",
    "Anchor Weight",
    "Server Wipe",
    "API Rate Limiting",
    "Environment Migration",
    "Cruelty Protocols",
    "Master’s Eye",
    "Chrono-Ledger",
    "KRAMPUSCHEWING",
    "KORPUS",
    "DIOGENES",
    "FairyFuse",
    "Job Fair Allocator",
    "Darwinian Surfaces",
    "Command Envelope Protocol",
];
#[allow(dead_code)]
const CODE_LABELS: [&str; 17] = [
    "CLASS_DEFINITION",
    "FUNCTION_DEFINITION",
    "IMPORT_STATEMENT",
    "DECORATOR",
    "DB_TABLE_NAME",
    "DB_SCHEMA_NAME",
    "API_ENDPOINT_DEFINITION",
    "SQL_QUERY",
    "CONFIG_KEY",
    "ENVIRONMENT_VARIABLE",
    "ONTOLOGY_TERM",
    "ERROR_EXCEPTION_TYPE",
    "PROTOCOL_OR_INTERFACE",
    "ALGORITHM_NAME",
    "SYSTEM_COMPONENT_NAME",
    "QUEUE_OR_WORKFLOW_NAME",
    "SCHEMA_OR_CONTRACT",
];
// (label, regex, word-boundary-before) extracted by AST; Python (?<!\w)
// emulated by a preceding-char check (regex crate has no lookaround).
const PATTERNS: [(&str, &str, bool); 32] = [
    ("CLASS_DEFINITION", "(?m)class\\s+([A-Za-z_]\\w*)\\s*(?:\\(|:)", true),
    ("FUNCTION_DEFINITION", "(?m)(?:async\\s+)?def\\s+([A-Za-z_]\\w*)\\s*\\(", true),
    ("IMPORT_STATEMENT", "(?m)^(?:from\\s+([A-Za-z_.][\\w.]*)\\s+)?import\\s+(.+)$", false),
    ("DECORATOR", "(?m)^@([A-Za-z_]\\w*(?:\\.[A-Za-z_]\\w*)*)", false),
    ("DB_TABLE_NAME", "(?im)CREATE\\s+(?:TEMPORARY\\s+)?TABLE\\s+(?:IF\\s+NOT\\s+EXISTS\\s+)?(?:lucidota_\\w+\\.)?(\\w+)", false),
    ("DB_TABLE_NAME", "(?i)(?:FROM|INTO|TABLE|FROM\\s+ONLY)\\s+(?:lucidota_\\w+\\.)?(\\w+)", false),
    ("DB_SCHEMA_NAME", "(?im)CREATE\\s+SCHEMA\\s+(?:IF\\s+NOT\\s+EXISTS\\s+)?(\\w+)", false),
    ("DB_SCHEMA_NAME", "(?i)SET\\s+search_path\\s+TO\\s+(\\w+)", false),
    ("API_ENDPOINT_DEFINITION", "(?im)@\\w+\\.(?:get|post|put|patch|delete|options|head|route)\\s*\\(\\s*['\\\"]([^'\\\"]+)['\\\"]", false),
    ("API_ENDPOINT_DEFINITION", "(?i)(?:\\.add_route|\\.add_api_route)\\s*\\(\\s*['\\\"]([^'\\\"]+)['\\\"]", false),
    ("ENVIRONMENT_VARIABLE", "(?:os\\.environ|os\\.getenv|environ)\\s*(?:\\.\\w+|[(\\[])\\s*['\\\"]?([A-Z_][A-Z0-9_]*)['\\\"]?", false),
    ("ENVIRONMENT_VARIABLE", "(?:os\\.environ|os\\.getenv|environ)\\s*(?:\\.\\w+|[(\\[])\\s*[\"\\']?([A-Z_][A-Z0-9_]*)[\"\\']?", false),
    ("ONTOLOGY_TERM", "\\b(ENTITY|ATTRIBUTE|RELATIONSHIP|FRICTION|LEVERAGE|VISIBILITY|ACTION|EVENT|TIME|PATTERN|HYPOTHESIS|CLAIM|EVIDENCE|ATOMIC_ID|SIGNAL|GLOW|TERM|TOOL|ALGORITHM|NAUGHTY|NICE|GROUP|OPERATOR|MODE|COMMENT)\\b", false),
    ("ERROR_EXCEPTION_TYPE", "(?m)class\\s+(\\w+Error|Error\\w+|Exception\\w*|Fault\\w*)\\s*\\(", false),
    ("ERROR_EXCEPTION_TYPE", "class\\s+(\\w+)\\s*\\(.*(?:Exception|Error|BaseException)", false),
    ("PROTOCOL_OR_INTERFACE", "class\\s+(\\w+)\\s*\\(.*Protocol\\)", false),
    ("PROTOCOL_OR_INTERFACE", "class\\s+(\\w+)\\s*\\(.*ABC\\)", false),
    ("PROTOCOL_OR_INTERFACE", "class\\s+(\\w+)\\s*\\(.*Interface\\)", false),
    ("ALGORITHM_NAME", "(?m)\\b(?:class|def|async\\s+def)\\s+(\\w+)(?:Bandit|Router|Ranker|Gate|Filter|Tree|Solver|Optimizer|Update|Delta|Coefficient|Entropy|Kernel|Hash|Dedupe|Partition|Motif|Attribution|Surrogate|Scheduler|Cipher|Schoolfield|Righting|Ambush|Leader|Election|Pruning|Avoidance|Sink|Rete|Estimate|Fold|Pheromone|HDC|NLP|LMS|SSIM|Minhash|Voronoi|RBF|KAN|LTC|VFE)\\b", false),
    ("ALGORITHM_NAME", "\\b(?:Bandit|Rete|Hoeffding|GA|Tropical|Sheaf|Koopman|Caputo|Path\\s*Signature|Diffusion\\s*Forcing|Ternary|Pheromone|Infotaxis|Physarum|Capybara|Serpentina|Chelydrid|Poikilotherm|Doomsday|Fisher|Thanatosis|Possum|Honeybee|Dendritic|Rectified\\s*Flow|Mistletoe|JEPA|Percyphon|Omni|Chaotic|Sprint|Liquid\\s*Time|State\\s*Space|Duality|Variational|Free\\s*Energy|Entropic|Bayes|Damper|Tropical\\s*Map|Belief|Rotor)\\b", false),
    ("SYSTEM_COMPONENT_NAME", "\\b(?:KRAMPUSCHEWING|KORPUS|DIOGENES|FairyFuse|Rainmaker|Chrono[_-]?Ledger|Indy[_-]?[Rr]eads|Treelite|Marrow|Rive[rrs]|Absurd|Chrono|Catch[ _-]?Me|Master[ _-]?Eye|Cruelty[ _-]?Protocols|Darwinian[ _-]?[Ss]urfaces|Body[ _-]?Capture|Claw|IronClaw|Bonsai|Obelisk|Manticore|Hydra|Cerberus|Sphinx|Gryphon|Phoenix|Basilisk|Chimera|Pegasus|Centaur|Minotaur|Cyclops|Golem|LUCIDOTA|LLXPRT|ALPHASLOP|Project[ _-]?2501)\\b", false),
    ("QUEUE_OR_WORKFLOW_NAME", "QUEUE_NAME\\s*=\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("QUEUE_OR_WORKFLOW_NAME", "WORKFLOW_NAME\\s*=\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("QUEUE_OR_WORKFLOW_NAME", "JOB_KIND\\s*=\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("QUEUE_OR_WORKFLOW_NAME", "WORKER_KEY\\s*=\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("SCHEMA_OR_CONTRACT", "\"schema\"\\s*:\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("SCHEMA_OR_CONTRACT", "__all__\\s*=\\s*\\[([^\\]]+)\\]", false),
    ("CONFIG_KEY", "(?i)config\\.([A-Za-z_]\\w*)", false),
    ("CONFIG_KEY", "(?i)settings\\.([A-Za-z_]\\w*)", false),
    ("CONFIG_KEY", "cfg\\[[\"\\']([^\"\\']+)[\"\\']\\]", false),
    ("CONFIG_KEY", "(?:get_config|get_setting)\\s*\\(\\s*[\"\\']([^\"\\']+)[\"\\']", false),
    ("SQL_QUERY", "(?i)(?:SELECT|INSERT|UPDATE|DELETE|CREATE|DROP|ALTER|TRUNCATE)\\s+[\\s\\S]*?(?:;|\\z)", false)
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

fn invisible(c: char) -> bool {
    is_invisible(c)
}
fn clean_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && !s.chars().any(invisible)
}
const MAX_TEXT_CHARS: usize = 20000;
const MAX_LABELS: usize = 64;
const MAX_SPANS: usize = 256;
fn span_json(start: usize, end: usize, text: &str, label: &str, backend: &str) -> Value {
    serde_json::json!({"start": start, "end": end, "text": text,
        "label": label, "score": 1.0, "backend": backend})
}
fn literal_fallback(text: &str, labels: &[String], case_sensitive: bool) -> Vec<Value> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<(usize, usize, String, Value)> = Vec::new();
    let mut seen: std::collections::HashSet<(usize, usize, String)> = Default::default();
    for label in labels {
        let mut candidates = vec![
            label.clone(),
            label.replace(" / ", " "),
            label.replace('-', " "),
        ];
        candidates.sort();
        candidates.dedup();
        // Python: sorted(candidates, key=len, reverse=True) — stable.
        candidates.sort_by_key(|a| std::cmp::Reverse(a.chars().count()));
        for phrase in candidates {
            if phrase.trim().is_empty() {
                continue;
            }
            let pchars: Vec<char> = phrase.chars().collect();
            if pchars.is_empty() || pchars.len() > chars.len() {
                continue;
            }
            for i in 0..=(chars.len() - pchars.len()) {
                let matched = (0..pchars.len()).all(|j| {
                    if case_sensitive {
                        chars[i + j] == pchars[j]
                    } else {
                        chars[i + j].to_lowercase().eq(pchars[j].to_lowercase())
                    }
                });
                if !matched {
                    continue;
                }
                let before_ok = i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
                let after = i + pchars.len();
                let after_ok = after >= chars.len()
                    || !(chars[after].is_alphanumeric() || chars[after] == '_');
                if !before_ok || !after_ok {
                    continue;
                }
                let key = (i, after, label.clone());
                if !seen.insert(key) {
                    continue;
                }
                let matched_text: String = chars[i..after].iter().collect();
                spans.push((
                    i,
                    after,
                    label.clone(),
                    span_json(i, after, &matched_text, label, "literal_fallback_no_gliner"),
                ));
            }
        }
    }
    spans.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    spans.into_iter().map(|s| s.3).collect()
}
fn code_fallback(text: &str) -> Vec<Value> {
    // Precompute byte->char offsets once (was O(text) per span).
    let mut offsets = vec![0usize; text.len() + 1];
    let mut ci = 0usize;
    for (bi, _) in text.char_indices() {
        offsets[bi] = ci;
        ci += 1;
    }
    offsets[text.len()] = ci;
    let mut spans: Vec<(usize, usize, String, Value)> = Vec::new();
    let mut seen: std::collections::HashSet<(usize, usize, String)> = Default::default();
    for (label, pat, boundary) in PATTERNS {
        let re = regex::Regex::new(pat).expect("extracted pattern compiles");
        for caps in re.captures_iter(text) {
            let m = caps.get(0).unwrap();
            if boundary {
                let before_ok = text[..m.start()]
                    .chars()
                    .last()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                if !before_ok {
                    continue;
                }
            }
            // Empty-entity matches are skipped; entity text itself is
            // the exact span slice below (was trimmed/reconstructed,
            // so text != text[start..end]).
            let first_group = (1..caps.len()).find_map(|gi| caps.get(gi));
            let probe = first_group.map_or(m.as_str(), |g| g.as_str());
            if probe.trim().is_empty() && m.as_str().trim().is_empty() {
                continue;
            }
            let (mut start, mut end) = (m.start(), m.end());
            for gi in 1..caps.len() {
                if let Some(g) = caps.get(gi) {
                    start = g.start();
                    end = g.end();
                    break;
                }
            }
            if label == "IMPORT_STATEMENT" {
                // Span was the first capture group while text was the
                // reconstructed "from X import Y": text != slice.
                start = m.start();
                end = m.end();
            }
            let entity = text[start..end].to_string();
            let (cs, ce) = (offsets[start], offsets[end]);
            let key = (cs, ce, label.to_string());
            if !seen.insert(key) {
                continue;
            }
            spans.push((
                cs,
                ce,
                label.to_string(),
                span_json(cs, ce, &entity, label, "code_entity_regex_fallback"),
            ));
        }
    }
    spans.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    spans.into_iter().map(|s| s.3).collect()
}
fn cap_text(text: &str) -> (String, bool) {
    let truncated = text.chars().count() > MAX_TEXT_CHARS;
    (text.chars().take(MAX_TEXT_CHARS).collect(), truncated)
}

fn strict_bool(input: &Value, key: &str, default: bool) -> Result<bool, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}
fn check_label_items(labels: &[String]) -> Result<(), OrganelleError> {
    let mut seen = std::collections::HashSet::new();
    for l in labels {
        if !clean_str(l) {
            return Err(err("labels must be non-blank and unpadded"));
        }
        if l.chars().count() > 256 {
            return Err(err("label exceeds 256 chars"));
        }
        if !seen.insert(l.to_lowercase()) {
            return Err(err("labels must be unique case-insensitively"));
        }
    }
    Ok(())
}
fn check_labels(labels: &[String], allow_empty: bool) -> Result<(), OrganelleError> {
    if labels.is_empty() && !allow_empty {
        return Err(err("labels must be non-empty"));
    }
    if labels.len() > MAX_LABELS {
        return Err(err("labels exceeds 64"));
    }
    check_label_items(labels)
}
fn check_text_cap(text: &str) -> Result<(), OrganelleError> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(err("text exceeds 20000 chars"));
    }
    Ok(())
}
fn check_identity(s: &str, what: &str) -> Result<(), OrganelleError> {
    if !clean_str(s) || s.chars().count() > 4096 {
        return Err(err(format!(
            "{what} must be a non-blank unpadded string of at most 4096 chars, no controls"
        )));
    }
    Ok(())
}
// Borrowed shape/total budget before cloning label strings.
fn labels_borrowed(v: &Value, max_count: Option<usize>) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("labels must be an array, got {}", shape(v))))?;
    if let Some(m) = max_count {
        if a.len() > m {
            return Err(err("labels exceeds 64"));
        }
    }
    let mut total = 0usize;
    for (i, x) in a.iter().enumerate() {
        let t = x
            .as_str()
            .ok_or_else(|| err(format!("labels[{i}] must be a string, got {}", shape(x))))?;
        total = total.saturating_add(t.chars().count());
        if total > 1_000_000 {
            return Err(err("labels total chars exceeds 1000000"));
        }
    }
    Ok(a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
}
fn text_field<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "literal" => {
            check_fields(input, &["text", "labels", "case_sensitive"])?;
            let case_sensitive = strict_bool(input, "case_sensitive", false)?;
            let labels = labels_borrowed(field(input, "labels")?, Some(MAX_LABELS))?;
            check_labels(&labels, false)?;
            let text = text_field(input, "text")?;
            check_text_cap(text)?;
            let spans = literal_fallback(text, &labels, case_sensitive);
            if spans.len() > 4096 {
                return Err(err("spans exceeds 4096"));
            }
            Ok(serde_json::json!({"spans": spans}))
        }
        "code_fallback" => {
            check_fields(input, &["text", "labels"])?;
            let keep = match input.get("labels") {
                None => None,
                Some(v) => {
                    let keep = labels_borrowed(v, Some(MAX_LABELS))?;
                    check_labels(&keep, true)?;
                    if keep.iter().any(|k| !CODE_LABELS.contains(&k.as_str())) {
                        return Err(err("labels must be known code labels"));
                    }
                    Some(keep)
                }
            };
            let text = text_field(input, "text")?;
            check_text_cap(text)?;
            let mut spans = code_fallback(text);
            if let Some(keep) = keep {
                spans.retain(|s| keep.iter().any(|k| k == s["label"].as_str().unwrap_or("")));
            }
            if spans.len() > 4096 {
                return Err(err("spans exceeds 4096"));
            }
            Ok(serde_json::json!({"spans": spans}))
        }
        "parse_labels" => {
            check_fields(input, &["raw"])?;
            let labels: Vec<String> = match input.get("raw") {
                None => DEFAULT_LABELS.iter().map(|s| s.to_string()).collect(),
                Some(v) => match v.as_str() {
                    Some("") => DEFAULT_LABELS.iter().map(|s| s.to_string()).collect(),
                    Some(raw) => {
                        if raw.chars().count() > 100_000 {
                            return Err(err("raw exceeds 100000 chars"));
                        }
                        let parts: Vec<String> = raw
                            .split(',')
                            .map(|p| p.trim().to_string())
                            .filter(|p| !p.is_empty())
                            .collect();
                        if parts.is_empty() {
                            return Err(err("raw contains no labels"));
                        }
                        parts
                    }
                    None => return Err(err(format!("raw must be a string, got {}", shape(v)))),
                },
            };
            check_label_items(&labels)?;
            if labels.len() > MAX_LABELS {
                // Was silently truncated to 64 (literal rejects >64).
                return Err(err("labels exceeds 64"));
            }
            Ok(serde_json::json!({"labels": labels}))
        }
        "extract" => {
            check_fields(
                input,
                &[
                    "text",
                    "labels",
                    "model",
                    "no_fallback",
                    "availability",
                    "generated_at",
                ],
            )?;
            if let Some(m) = input.get("model") {
                if !m.is_null() {
                    return Err(err(format!(
                        "model must be null, got {}; GLiNER model backend is not in this organelle; fallback only (labelled)",
                        shape(m)
                    )));
                }
            }
            let no_fallback = strict_bool(input, "no_fallback", false)?;
            let availability = match input.get("availability") {
                None => "ModuleNotFoundError: No module named 'gliner'".to_string(),
                Some(v) => {
                    let a = v.as_str().ok_or_else(|| {
                        err(format!("availability must be a string, got {}", shape(v)))
                    })?;
                    check_identity(a, "availability")?;
                    a.to_string()
                }
            };
            if let Some(g) = input.get("generated_at") {
                if !g.is_null() {
                    let t = g.as_str().ok_or_else(|| {
                        err(format!("generated_at must be a string, got {}", shape(g)))
                    })?;
                    check_identity(t, "generated_at")?;
                }
            }
            let raw_text = text_field(input, "text")?;
            if raw_text.chars().count() > 1_000_000 {
                return Err(err("text exceeds 1000000 chars"));
            }
            let (text, truncated) = cap_text(raw_text);
            let mut labels = match input.get("labels") {
                None => Vec::new(),
                Some(v) => labels_borrowed(v, None)?,
            };
            if labels.is_empty() {
                labels = DEFAULT_LABELS.iter().map(|s| s.to_string()).collect();
            } else {
                // Validate before the documented 64-label truncation.
                check_label_items(&labels)?;
            }
            // Wave149: label/span truncation was silent (only text
            // truncation was disclosed); disclose both.
            let labels_truncated = labels.len() > MAX_LABELS;
            labels.truncate(MAX_LABELS);
            let (spans, backend) = if no_fallback {
                (Vec::new(), "gliner_missing_or_model_unspecified")
            } else {
                (
                    literal_fallback(&text, &labels, false),
                    "literal_fallback_no_gliner",
                )
            };
            let spans_truncated = spans.len() > MAX_SPANS;
            let spans: Vec<Value> = spans.into_iter().take(MAX_SPANS).collect();
            Ok(serde_json::json!({
                "schema": "lucidota.proof_hoard.gliner_zero_shot_extractor.v1",
                "generated_at": input["generated_at"],
                "text_sha256": sha256_hex(text.as_bytes()),
                "text_length": text.chars().count(),
                "labels": labels, "backend": backend,
                "backend_detail": {"backend": backend,
                    "availability": availability,
                    "install_command": "pip install gliner"},
                "install_instruction": "pip install gliner",
                "text_truncated": truncated,
                "labels_truncated": labels_truncated,
                "spans_truncated": spans_truncated,
                "span_count": spans.len(), "spans": spans}))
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
        name: "gliner-fallback".to_string(), codon: "gl".to_string(),
        version: "1.0.0".to_string(), description: "Reference GLiNER literal/code-entity fallback extractor (ALGOS gliner_zero_shot_extractor.py port; model backend supplied/rejected)".to_string(),
        contracts: vec![Contract { op: "literal".to_string(), description: "Literal label matching with offset spans; text capped 20000 chars; labels 1..=64 unique case-insensitively; case_sensitive default false".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text","labels"],"properties":{"text":{"type":"string","maxLength":20000},"labels":{"type":"array","maxItems":64,"items":{"type":"string","maxLength":256}},"case_sensitive":{"type":"boolean"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "code_fallback".to_string(), description: "Regex code-entity extraction; text capped 20000 chars; labels known code labels only capped 64".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":20000},"labels":{"type":"array","maxItems":64,"items":{"type":"string","maxLength":256}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "parse_labels".to_string(), description: "Parse comma labels or defaults; raw capped 100000 chars; empty raw gives defaults; labels capped 64 unique case-insensitively".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"raw":{"type":"string","maxLength":100000}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "extract".to_string(), description: "Fallback extract envelope (no model); model must be null; text capped 1000000 chars truncated to 20000 disclosed; spans capped 256 disclosed; labels truncated to 64 disclosed".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"labels":{"type":"array","items":{"type":"string","maxLength":256}},"model":{"type":"null"},"no_fallback":{"type":"boolean"},"availability":{"type":"string","maxLength":4096},"generated_at":{"maxLength":4096}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
