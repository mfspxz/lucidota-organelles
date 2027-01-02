//! ref-entropic-damper (codon `ed`) — exact port of
//! remote-migrations/diogenes/ALGOS/entropic_bayes_damper.py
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

/// Wave153: extended invisible set (variation selectors incl.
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
/// Wave153: name the actual JSON shape; missing vs null vs mistyped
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
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn nz(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
fn check_text(text: &str) -> Result<(), OrganelleError> {
    if text.chars().count() > 1_000_000 {
        return Err(err("text exceeds 1000000 chars"));
    }
    Ok(())
}
#[allow(dead_code)]
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 round silently through as_f64; compare magnitude first.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i < -9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| exact_f64(x).ok_or_else(|| err("finite numbers required")))
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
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
    str_list_named(v, "value")
}
fn str_list_named(v: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{key}[{i}] must be a string, got {}", shape(x))))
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

// CPython random.Random (int seed) exact port, minimal subset: MT19937
// init_by_array + random() (same code as batch3 ref-bandit/ref-hdc).
pub struct PyRandom {
    mt: [u32; 624],
    idx: usize,
}
impl PyRandom {
    pub fn new(seed: i128) -> Self {
        let mut r = PyRandom {
            mt: [0; 624],
            idx: 624,
        };
        let mut key: Vec<u32> = Vec::new();
        let mut s = seed.unsigned_abs();
        if s == 0 {
            key.push(0);
        }
        while s > 0 {
            key.push((s & 0xffff_ffff) as u32);
            s >>= 32;
        }
        r.init_by_array(&key);
        r
    }
    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..624 {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.idx = 624;
    }
    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..624.max(key.len()) {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1664525)))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
        }
        self.mt[0] = 0x8000_0000;
    }
    pub fn genrand_uint32(&mut self) -> u32 {
        if self.idx >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
                self.mt[i] =
                    self.mt[(i + 397) % 624] ^ (y >> 1) ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.idx = 0;
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) / 9007199254740992.0
    }
}

const FEATURE_REGEXES: [(&str, &str); 7] = [
    ("EVIDENCE", "(?i)\\b(?:evidence|verify|verified|confirm|confirmed|source|sourced|citation|receipt|hash|sha256|screenshot|record|log|document|proof|fact|facts|check|checked|audit)\\b"),
    ("PLANNING", "(?i)\\b(?:plan|checklist|steps?|sequence|timeline|roadmap|phase|priority|prioritize|triage|criteria|protocol|procedure|schedule|budget|scope|test|smoke)\\b"),
    ("DELAY", "(?i)\\b(?:pause|sleep|wait|tomorrow|later|hold|cool\\s?down|de[- ]?escalate|not\\s?now|before\\s?i|first|after|review)\\b"),
    ("SUPPORT", "(?i)\\b(?:ask|call|text|friend|friends|rowyn|kai|chance|doctor|therapist|lawyer|advocate|support|help|community|team|handoff|delegate)\\b"),
    ("BOUNDARY", "(?i)\\b(?:boundary|boundaries|walk\\s?away|no\\s?contact|do\\s?not|don't|stop|limit|refuse|protect|safe|safety|lock|redact|privacy|permission|consent)\\b"),
    ("OUTCOME", "(?i)\\b(?:done|shipped|finished|complete|resolved|succeeded|passed|paid|safe|sent|filed|closed|fixed|working|green|verified)\\b"),
    ("IMPULSIVE", "(?i)\\b(?:rage|impulsive|panic|panicking|spiral|doom|fuck\\s?it|right\\s?now|immediate|now|asap)\\b"),
];

fn prob(v: f64, key: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() && (0.0..=1.0).contains(&v) {
        Ok(nz(v))
    } else {
        Err(err(format!("{key} must be a number in [0,1]")))
    }
}
fn nonneg(v: f64, key: &str) -> Result<f64, OrganelleError> {
    if v.is_finite() && v >= 0.0 {
        Ok(nz(v))
    } else {
        Err(err(format!("{key} must be a finite number >= 0")))
    }
}
fn req_prob(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    prob(num(input, key)?, key)
}
fn opt_prob(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    prob(num_or(input, key, default)?, key)
}
fn req_nonblank<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    match v.as_str() {
        Some(s)
            if !s.is_empty()
                && s.trim() == s
                && s.len() <= 4096
                && !s.chars().any(is_invisible) =>
        {
            Ok(s)
        }
        Some(_) => Err(err(format!(
            "{key} must be a non-blank unpadded string, no invisible/control"
        ))),
        None => Err(err(format!("{key} must be a string, got {}", shape(v)))),
    }
}
fn damper_params(input: &Value) -> Result<(f64, f64), OrganelleError> {
    Ok((
        opt_prob(input, "lam", 0.9)?,
        nonneg(num_or(input, "alpha", 0.05)?, "alpha")?,
    ))
}
fn extract_features(text: &str) -> Vec<(String, usize)> {
    static RES: std::sync::OnceLock<Vec<regex::Regex>> = std::sync::OnceLock::new();
    let res = RES.get_or_init(|| {
        FEATURE_REGEXES
            .iter()
            .map(|(_, p)| regex::Regex::new(p).unwrap())
            .collect()
    });
    let mut out = Vec::new();
    for ((name, _), re) in FEATURE_REGEXES.iter().zip(res) {
        let count = re.find_iter(text).count();
        if count > 0 {
            out.push((name.to_string(), count));
        }
    }
    out
}
fn shannon(counts: &[usize]) -> f64 {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return 0.0;
    }
    -counts
        .iter()
        .map(|&c| {
            let p = c as f64 / total as f64;
            p * p.ln() // Wave153: (p+1e-12) fudge made single-family entropy negative
        })
        .sum::<f64>()
}
fn normalised(counts: &[usize]) -> f64 {
    if counts.is_empty() {
        return 0.0;
    }
    shannon(counts) / (FEATURE_REGEXES.len() as f64).ln()
}
fn pruning(t: f64, lam: f64, alpha: f64) -> f64 {
    (lam * (-alpha * t).exp()).min(1.0)
}
fn hybrid_likelihood(raw: f64, t: f64, w_c: f64, h: f64, lam: f64, alpha: f64) -> f64 {
    raw * (1.0 - pruning(t, lam, alpha) * w_c * h).max(0.0)
}
#[allow(clippy::too_many_arguments)]
fn bayesian_update(
    prior_in: f64,
    posterior_in: f64,
    evidence_ids: &[String],
    ev_id: &str,
    ev_class: &str,
    ev_text: &str,
    raw_lr: f64,
    t: f64,
    class_weights: &Value,
    lam: f64,
    alpha: f64,
) -> Result<(f64, Vec<String>), OrganelleError> {
    let w_c = class_weights[ev_class].as_f64().unwrap_or(0.0);
    let counts: Vec<usize> = extract_features(ev_text).iter().map(|(_, c)| *c).collect();
    let ell = hybrid_likelihood(raw_lr, t, w_c, normalised(&counts), lam, alpha);
    // posterior_in == 0 is the unset sentinel only for the update op
    // (prior_in == prior there); sequence passes prior_in == posterior
    // so an exactly-zero posterior stays absorbing instead of
    // resurrecting the original prior.
    let prior = if posterior_in > 0.0 || prior_in == posterior_in {
        posterior_in
    } else {
        prior_in
    };
    let numerator = prior * ell;
    let denominator = numerator + (1.0 - prior);
    if denominator == 0.0 || !denominator.is_finite() {
        return Err(err("bayesian update undefined (zero denominator)"));
    }
    let posterior = numerator / denominator;
    let mut ids = evidence_ids.to_vec();
    ids.push(ev_id.to_string());
    Ok((posterior, ids))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "features" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            check_text(&text)?;
            let feats = extract_features(&text);
            let counts: Vec<usize> = feats.iter().map(|(_, c)| *c).collect();
            let obj: serde_json::Map<String, Value> = feats
                .iter()
                .map(|(n, c)| (n.clone(), serde_json::json!(c)))
                .collect();
            Ok(serde_json::json!({"features": Value::Object(obj),
                "shannon_entropy": nz(shannon(&counts)),
                "normalised_entropy": nz(normalised(&counts))}))
        }
        "weights" => {
            check_fields(input, &["classifications"])?;
            let classes_v = field(input, "classifications")?;
            let raw_classes = classes_v.as_array().ok_or_else(|| {
                err(format!(
                    "classifications must be an array, got {}",
                    shape(classes_v)
                ))
            })?;
            if raw_classes.len() > 100_000
                || raw_classes
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| s.len())
                    .sum::<usize>()
                    > 1_000_000
            {
                return Err(err("classifications exceeds count/total-char budget"));
            }
            let classes = str_list_named(classes_v, "classifications")?;
            if classes.iter().any(|c| {
                c.is_empty() || c.trim() != c || c.len() > 4096 || c.chars().any(is_invisible)
            }) {
                return Err(err("classifications must be non-blank unpadded strings"));
            }
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            for c in &classes {
                *counts.entry(c.clone()).or_insert(0) += 1;
            }
            let total = classes.len() as f64;
            let weights: serde_json::Map<String, Value> = if total == 0.0 {
                Default::default()
            } else {
                counts
                    .iter()
                    .map(|(k, v)| (k.clone(), serde_json::json!(*v as f64 / total)))
                    .collect()
            };
            Ok(serde_json::json!({"weights": Value::Object(weights)}))
        }
        "pruning" => {
            check_fields(input, &["t", "lam", "alpha"])?;
            let (lam, alpha) = damper_params(input)?;
            Ok(serde_json::json!({"probability": nz(pruning(
                nonneg(num(input, "t")?, "t")?, lam, alpha))}))
        }
        "hybrid_likelihood" => {
            check_fields(
                input,
                &[
                    "raw_likelihood",
                    "t",
                    "classification_weight",
                    "entropy_factor",
                    "lam",
                    "alpha",
                ],
            )?;
            let (lam, alpha) = damper_params(input)?;
            let likelihood = hybrid_likelihood(
                nonneg(num(input, "raw_likelihood")?, "raw_likelihood")?,
                nonneg(num(input, "t")?, "t")?,
                opt_prob(input, "classification_weight", 0.0)?,
                opt_prob(input, "entropy_factor", 0.0)?,
                lam,
                alpha,
            );
            if !likelihood.is_finite() {
                return Err(err("likelihood not finite"));
            }
            Ok(serde_json::json!({"likelihood": nz(likelihood)}))
        }
        "update" => {
            check_fields(
                input,
                &[
                    "hypothesis",
                    "evidence",
                    "raw_likelihood",
                    "t",
                    "class_weights",
                    "lam",
                    "alpha",
                ],
            )?;
            let hyp = field(input, "hypothesis")?;
            let ev = field(input, "evidence")?;
            if !hyp.is_object() {
                return Err(err(format!(
                    "hypothesis must be an object, got {}",
                    shape(hyp)
                )));
            }
            if !ev.is_object() {
                return Err(err(format!(
                    "evidence must be an object, got {}",
                    shape(ev)
                )));
            }
            check_fields(hyp, &["id", "prior", "posterior", "evidence_ids"])?;
            check_fields(ev, &["id", "classification", "text"])?;
            let hyp_id = req_nonblank(hyp, "id")?;
            let prior = req_prob(hyp, "prior")?;
            let posterior_in = opt_prob(hyp, "posterior", 0.0)?;
            let ids = match hyp.get("evidence_ids") {
                None => Vec::new(),
                Some(v) => {
                    let ids = str_list_named(v, "evidence_ids")?;
                    if ids.len() > 100_000 {
                        return Err(err("evidence_ids exceeds 100000"));
                    }
                    let mut seen = std::collections::HashSet::new();
                    for id in &ids {
                        if id.is_empty()
                            || id.trim() != id
                            || id.len() > 4096
                            || id.chars().any(is_invisible)
                            || !seen.insert(id.clone())
                        {
                            return Err(err("evidence_ids must be unique non-blank strings"));
                        }
                    }
                    ids
                }
            };
            let ev_id = req_nonblank(ev, "id")?;
            if ids.iter().any(|id| id == ev_id) {
                return Err(err("evidence id already recorded"));
            }
            let ev_class = req_nonblank(ev, "classification")?;
            let ev_text_v = field(ev, "text")?;
            let ev_text = ev_text_v
                .as_str()
                .ok_or_else(|| err(format!("text must be a string, got {}", shape(ev_text_v))))?;
            check_text(ev_text)?;
            let class_weights = field(input, "class_weights")?;
            let weights_obj = class_weights.as_object().ok_or_else(|| {
                err(format!(
                    "class_weights must be an object, got {}",
                    shape(class_weights)
                ))
            })?;
            if weights_obj.len() > 100_000 {
                return Err(err("class_weights exceeds 100000"));
            }
            if !weights_obj.contains_key(ev_class) {
                return Err(err("evidence classification missing from class_weights"));
            }
            for (k, v) in weights_obj {
                if k.is_empty() || k.trim() != k || k.len() > 4096 || k.chars().any(is_invisible) {
                    return Err(err("class_weights keys must be non-blank unpadded"));
                }
                let w = v
                    .as_f64()
                    .ok_or_else(|| err("class_weights value must be a number in [0,1]"))?;
                prob(w, "class_weights value")?;
            }
            let (lam, alpha) = damper_params(input)?;
            let (posterior, ids) = bayesian_update(
                prior,
                posterior_in,
                &ids,
                ev_id,
                ev_class,
                ev_text,
                nonneg(num(input, "raw_likelihood")?, "raw_likelihood")?,
                nonneg(num(input, "t")?, "t")?,
                class_weights,
                lam,
                alpha,
            )?;
            Ok(serde_json::json!({"id": hyp_id, "prior": nz(prior),
                "posterior": nz(posterior), "evidence_ids": ids}))
        }
        "sequence" => {
            check_fields(
                input,
                &[
                    "hypothesis_id",
                    "evidences",
                    "prior",
                    "lam",
                    "alpha",
                    "raw_likelihoods",
                    "seed",
                ],
            )?;
            let hypothesis_id = req_nonblank(input, "hypothesis_id")?;
            let evs_v = field(input, "evidences")?;
            let mut evs = evs_v
                .as_array()
                .ok_or_else(|| err(format!("evidences must be an array, got {}", shape(evs_v))))?
                .clone();
            if evs.is_empty() || evs.len() > 10_000 {
                return Err(err("evidences must have 1..=10000 entries"));
            }
            if evs
                .iter()
                .filter_map(|e| e["text"].as_str())
                .map(|s| s.len())
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("evidences total text exceeds 1000000 chars"));
            }
            if input.get("seed").is_some() && input.get("raw_likelihoods").is_some() {
                return Err(err("seed and raw_likelihoods are mutually exclusive"));
            }
            // Validate every evidence before sorting: mistyped timestamps
            // previously sorted as t=0 and blank ids were recorded.
            let mut seen_ids = std::collections::HashSet::new();
            for (ei, ev) in evs.iter().enumerate() {
                if !ev.is_object() {
                    return Err(err(format!(
                        "evidences[{ei}] must be an object, got {}",
                        shape(ev)
                    )));
                }
                check_fields(ev, &["id", "classification", "text", "timestamp"])?;
                let id = req_nonblank(ev, "id")?;
                if !seen_ids.insert(id.to_string()) {
                    return Err(err("evidence ids must be unique"));
                }
                req_nonblank(ev, "classification")?;
                let text_v = field(ev, "text")?;
                match text_v.as_str() {
                    Some(t) => check_text(t)?,
                    None => {
                        return Err(err(format!("text must be a string, got {}", shape(text_v))))
                    }
                }
                nonneg(num(ev, "timestamp")?, "timestamp")?;
            }
            // Python sorted() stable by timestamp.
            evs.sort_by(|a, b| {
                a["timestamp"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .partial_cmp(&b["timestamp"].as_f64().unwrap_or(0.0))
                    .unwrap()
            });
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            for e in &evs {
                *counts
                    .entry(e["classification"].as_str().unwrap_or("").to_string())
                    .or_insert(0) += 1;
            }
            let total = evs.len() as f64;
            let class_w: Value = if total == 0.0 {
                serde_json::json!({})
            } else {
                Value::Object(
                    counts
                        .iter()
                        .map(|(k, v)| (k.clone(), serde_json::json!(*v as f64 / total)))
                        .collect(),
                )
            };
            let prior = opt_prob(input, "prior", 0.5)?;
            let (lam, alpha) = damper_params(input)?;
            let supplied = match input.get("raw_likelihoods") {
                None => None,
                Some(v) => {
                    let a = v
                        .as_array()
                        .ok_or_else(|| err("raw_likelihoods must be an array"))?;
                    if a.len() != evs.len() {
                        return Err(err("raw_likelihoods length must equal evidences length"));
                    }
                    let mut vals = Vec::with_capacity(a.len());
                    for x in a {
                        let x =
                            exact_f64(x).ok_or_else(|| err("raw_likelihoods numbers required"))?;
                        vals.push(nonneg(x, "raw_likelihoods")?);
                    }
                    Some(vals)
                }
            };
            let seed = match input.get("seed") {
                None => None,
                Some(v) => Some(v.as_i64().ok_or_else(|| err("seed must be an integer"))?),
            };
            let mut rng = match (seed, &supplied) {
                (Some(seed), _) => Some(PyRandom::new(seed as i128)),
                (None, Some(_)) => None,
                (None, None) => {
                    return Err(err(
                        "seed (int) or raw_likelihoods required; unseeded rejected",
                    ))
                }
            };
            let (mut posterior, mut ids) = (prior, Vec::new());
            for (idx, ev) in evs.iter().enumerate() {
                let raw_lr = match (&mut rng, &supplied) {
                    (Some(r), _) => 1.0 + 0.5 * r.random(),
                    (None, Some(s)) => s[idx],
                    _ => unreachable!(),
                };
                let (p, i2) = bayesian_update(
                    posterior,
                    posterior,
                    &ids,
                    ev["id"].as_str().unwrap_or(""),
                    ev["classification"].as_str().unwrap_or(""),
                    ev["text"].as_str().unwrap_or(""),
                    raw_lr,
                    ev["timestamp"].as_f64().unwrap_or(0.0),
                    &class_w,
                    lam,
                    alpha,
                )?;
                posterior = p;
                ids = i2;
            }
            Ok(serde_json::json!({"id": hypothesis_id,
                "prior": nz(prior), "posterior": nz(posterior), "evidence_ids": ids}))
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
        name: "entropic-damper".to_string(),
        codon: "ed".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference entropic Bayes damper organelle (ALGOS entropic_bayes_damper.py port); text <=1000000 chars; lam in [0,1]; alpha finite >= 0; evidence_ids unique non-blank"
                .to_string(),
        contracts: vec![
            Contract {
                op: "features".to_string(),
                description: "Regex feature-family counts + entropies".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000}},"required":["text"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "weights".to_string(),
                description: "Classification weights".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"classifications":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000}},"required":["classifications"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "pruning".to_string(),
                description: "Decreasing pruning probability".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"t":{"type":"number","minimum":0},"lam":{"type":"number","minimum":0,"maximum":1,"default":0.9},"alpha":{"type":"number","minimum":0,"default":0.05}},"required":["t"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hybrid_likelihood".to_string(),
                description: "Entropy-damped likelihood".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"raw_likelihood":{"type":"number","minimum":0},"t":{"type":"number","minimum":0},"classification_weight":{"type":"number","minimum":0,"maximum":1,"default":0},"entropy_factor":{"type":"number","minimum":0,"maximum":1,"default":0},"lam":{"type":"number","minimum":0,"maximum":1,"default":0.9},"alpha":{"type":"number","minimum":0,"default":0.05}},"required":["raw_likelihood","t"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "Bayesian update with damped likelihood".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"hypothesis":{"type":"object","additionalProperties":false,"properties":{"id":{"type":"string","maxLength":4096},"prior":{"type":"number","minimum":0,"maximum":1},"posterior":{"type":"number","minimum":0,"maximum":1,"default":0},"evidence_ids":{"type":"array","items":{"type":"string","maxLength":4096},"maxItems":100000}},"required":["id","prior"]},"evidence":{"type":"object","additionalProperties":false,"properties":{"id":{"type":"string","maxLength":4096},"classification":{"type":"string","maxLength":4096},"text":{"type":"string","maxLength":1000000}},"required":["id","classification","text"]},"raw_likelihood":{"type":"number","minimum":0},"t":{"type":"number","minimum":0},"class_weights":{"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":1}},"lam":{"type":"number","minimum":0,"maximum":1,"default":0.9},"alpha":{"type":"number","minimum":0,"default":0.05}},"required":["hypothesis","evidence","raw_likelihood","t","class_weights"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sequence".to_string(),
                description: "Process evidence sequence (int seed)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"evidences":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{"id":{"type":"string","maxLength":4096},"classification":{"type":"string","maxLength":4096},"text":{"type":"string","maxLength":1000000},"timestamp":{"type":"number","minimum":0}},"required":["id","classification","text","timestamp"]},"maxItems":10000},"hypothesis_id":{"type":"string","maxLength":4096},"prior":{"type":"number","minimum":0,"maximum":1,"default":0.5},"lam":{"type":"number","minimum":0,"maximum":1,"default":0.9},"alpha":{"type":"number","minimum":0,"default":0.05},"raw_likelihoods":{"type":"array","items":{"type":"number","minimum":0},"maxItems":10000},"seed":{"type":"integer"}},"required":["evidences","hypothesis_id"]}),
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
