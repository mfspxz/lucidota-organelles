//! ref-decision-hygiene (codon `dh`) — exact port of
//! remote-migrations/diogenes/ALGOS/decision_hygiene.py
//! (batch6 lane S). ReadOnly, Proven.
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

/// Wave152: extended invisible set (variation selectors incl.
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
/// Wave152: name the actual JSON shape; missing vs null vs mistyped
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
fn format_char(c: char) -> bool {
    // ZWJ + variation selectors are legitimate grapheme parts (wave115).
    !c.is_control()
        && is_invisible(c)
        && c != '\u{200d}'
        && !matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}
fn capped_text(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let t = text_of(input, key)?;
    if t.chars().any(format_char) {
        return Err(err(format!(
            "{key} contains bidi/invisible format characters"
        )));
    }
    if t.chars().count() > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 chars")));
    }
    Ok(t)
}
fn rows_of(input: &Value) -> Result<&Vec<Value>, OrganelleError> {
    let rows_v = field(input, "rows")?;
    let rows = rows_v
        .as_array()
        .ok_or_else(|| err(format!("rows must be an array, got {}", shape(rows_v))))?;
    if rows.len() > 100_000 {
        return Err(err("rows exceed 100000 entries"));
    }
    for (i, r) in rows.iter().enumerate() {
        if !r.is_object() {
            return Err(err(format!(
                "rows[{i}] must be an object, got {}",
                shape(r)
            )));
        }
    }
    Ok(rows)
}

fn py_round(x: f64, ndigits: i32) -> f64 {
    // CPython round(): round-half-even on the exact binary value.
    let p = 10f64.powi(ndigits);
    let r = (x * p).round_ties_even() / p;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

// Mini matcher for the source patterns: \b(?:alt|...)\b, re.I, findall
// semantics (leftmost, alt order, non-overlapping). Alt syntax supported:
// literal chars, \s+ \s? \$? \d+ [- ]?  (all that the source uses).
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn match_alt(pat: &[char], text: &[char], mut ti: usize) -> Option<usize> {
    let mut pi = 0;
    while pi < pat.len() {
        if pat[pi] == '\\' && pi + 2 < pat.len() {
            let (kind, quant) = (pat[pi + 1], pat[pi + 2]);
            if quant == '+' || quant == '?' {
                let pred = |c: char| match kind {
                    's' => c.is_whitespace(),
                    'd' => c.is_ascii_digit(),
                    '$' => c == '$',
                    _ => false,
                };
                let start = ti;
                while ti < text.len() && pred(text[ti]) {
                    ti += 1;
                    if quant == '?' {
                        break;
                    }
                }
                if quant == '+' && ti == start {
                    return None;
                }
                pi += 3;
                continue;
            }
        }
        if pat[pi] == '[' {
            // [- ]? class
            let close = pat.iter().position(|&c| c == ']')?;
            let class = &pat[pi + 1..close];
            if ti < text.len() && class.contains(&text[ti]) {
                ti += 1;
            }
            pi = close + 2;
            continue; // skip "]?"
        }
        if pi + 1 < pat.len() && pat[pi + 1] == '?' {
            // literal char optional, e.g. steps?
            if ti < text.len() && text[ti].eq_ignore_ascii_case(&pat[pi]) {
                ti += 1;
            }
            pi += 2;
            continue;
        }
        if ti >= text.len() || !text[ti].eq_ignore_ascii_case(&pat[pi]) {
            return None;
        }
        ti += 1;
        pi += 1;
    }
    Some(ti)
}
fn count_pattern(text: &str, alts: &[&str]) -> i64 {
    let t: Vec<char> = text.chars().collect();
    let pats: Vec<Vec<char>> = alts.iter().map(|a| a.chars().collect()).collect();
    let (mut i, mut n) = (0usize, 0i64);
    while i < t.len() {
        let mut matched = None;
        for p in &pats {
            // leading \b: word-ness flips between prev char and alt head
            let prev_word = i > 0 && is_word(t[i - 1]);
            let head_word = p.first().map(|c| is_word(*c)).unwrap_or(false);
            if prev_word == head_word {
                continue;
            }
            if let Some(end) = match_alt(p, &t, i) {
                // trailing \b
                let last_word = end > i && is_word(t[end - 1]);
                let next_word = end < t.len() && is_word(t[end]);
                if last_word != next_word {
                    matched = Some(end);
                    break;
                }
            }
        }
        match matched {
            Some(end) => {
                n += 1;
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    n
}
fn counts(text: &str) -> Value {
    serde_json::json!({
      "evidence_count": count_pattern(text, &["evidence","verify","verified","confirm","confirmed","source","sourced","citation","receipt","hash","sha256","screenshot","record","log","document","proof","fact","facts","check","checked","audit"]),
      "planning_count": count_pattern(text, &["plan","checklist","steps?","sequence","timeline","roadmap","phase","priority","prioritize","triage","criteria","protocol","procedure","schedule","budget","scope","test","smoke"]),
      "delay_count": count_pattern(text, &["pause","sleep","wait","tomorrow","later","hold","cool down","de[- ]?escalate","not now","before i","first","after","review"]),
      "support_count": count_pattern(text, &["ask","call","text","friend","friends","rowyn","kai","chance","doctor","therapist","lawyer","advocate","support","help","community","team","handoff","delegate"]),
      "boundary_count": count_pattern(text, &["boundary","boundaries","walk away","no contact","do not","don't","stop","limit","refuse","protect","safe","safety","lock","redact","privacy","permission","consent"]),
      "outcome_count": count_pattern(text, &["done","shipped","finished","complete","resolved","succeeded","passed","paid","safe","sent","filed","closed","fixed","working","green","verified"]),
      "impulsive_count": count_pattern(text, &["rage","impulsive","panic","panicking","spiral","doom","fuck it","right now","immediately","tonight","destroy","revenge","scorched","burn it","quit","give up"]),
      "scarcity_count": count_pattern(text, &["broke","homeless","last\\s+\\$?\\d+","\\$\\s?\\d+\\s+to my name","can't afford","cannot afford","rent due","no money","starving","desperate","no sleep","exhausted"]),
      "risk_count": count_pattern(text, &["kill","die","suicide","suicidal","self[- ]?harm","overdose","hurt myself","danger","unsafe","crisis","collapse"]) })
}
const COUNT_KEYS: [&str; 9] = [
    "evidence_count",
    "planning_count",
    "delay_count",
    "support_count",
    "boundary_count",
    "outcome_count",
    "impulsive_count",
    "scarcity_count",
    "risk_count",
];
fn score(c: &Value) -> Result<(i64, &'static str), OrganelleError> {
    let obj = c
        .as_object()
        .ok_or_else(|| err(format!("counts must be an object, got {}", shape(c))))?;
    for k in obj.keys() {
        if !COUNT_KEYS.contains(&k.as_str()) {
            return Err(err(format!("unknown count {}", echo(k))));
        }
    }
    let g = |k: &str| -> Result<i128, OrganelleError> {
        match obj.get(k) {
            None => Ok(0),
            Some(v) => v
                .as_i64()
                .filter(|n| (0..=1_000_000_000).contains(n))
                .map(|n| n as i128)
                .ok_or_else(|| {
                    err(format!(
                        "{k} must be an integer in [0, 1000000000], got {}",
                        shape(v)
                    ))
                }),
        }
    };
    let positive = g("evidence_count")? * 1600
        + g("planning_count")? * 1200
        + g("delay_count")? * 1400
        + g("support_count")? * 1000
        + g("boundary_count")? * 1200
        + g("outcome_count")? * 800;
    let negative =
        g("impulsive_count")? * 1500 + g("scarcity_count")? * 700 + g("risk_count")? * 1200;
    let s = (positive - negative).clamp(-10000, 10000) as i64;
    let label = if g("risk_count")? != 0 && s < 2500 {
        "critical_risk_or_pain_signal"
    } else if s >= 7000 {
        "high_decision_hygiene"
    } else if s >= 3000 {
        "improving_decision_hygiene"
    } else if s <= -2500 {
        "strained_decision_context"
    } else {
        "neutral_or_unclear"
    };
    Ok((s, label))
}
fn days_in_month(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}
fn valid_month(ts: &str) -> bool {
    // YYYY-MM exactly, or YYYY-MM-DD with optional [T ]time suffix.
    let b = ts.as_bytes();
    if b.len() < 7
        || !b[..4].iter().all(|c| c.is_ascii_digit())
        || b[4] != b'-'
        || !b[5].is_ascii_digit()
        || !b[6].is_ascii_digit()
    {
        return false;
    }
    let (y, m) = (
        ts[..4].parse::<u32>().unwrap_or(0),
        ts[5..7].parse::<u32>().unwrap_or(0),
    );
    if y == 0 || !(1..=12).contains(&m) {
        return false;
    }
    if b.len() == 7 {
        return true;
    }
    valid_day(ts, y, m)
}
fn valid_day(ts: &str, y: u32, m: u32) -> bool {
    let b = ts.as_bytes();
    if b.len() < 10 || b[7] != b'-' || !b[8].is_ascii_digit() || !b[9].is_ascii_digit() {
        return false;
    }
    let d = ts[8..10].parse::<u32>().unwrap_or(0);
    if y == 0 || d == 0 || d > days_in_month(y, m) {
        return false;
    }
    if b.len() == 10 {
        return true;
    }
    // Time suffix must be a real time, not arbitrary garbage after
    // T/space: HH:MM[:SS[.frac]] with optional Z or +/-HH:MM offset.
    if b[10] != b'T' && b[10] != b' ' {
        return false;
    }
    valid_time(&ts[11..])
}
fn valid_time(s: &str) -> bool {
    let b = s.as_bytes();
    let dig = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
    if !(dig(0) && dig(1) && b.get(2) == Some(&b':') && dig(3) && dig(4)) {
        return false;
    }
    let hh: u32 = s[0..2].parse().unwrap_or(99);
    let mm: u32 = s[3..5].parse().unwrap_or(99);
    if hh > 23 || mm > 59 {
        return false;
    }
    let mut rest = &s[5..];
    if let Some(r) = rest.strip_prefix(':') {
        let rb = r.as_bytes();
        if !(rb.first().is_some_and(|c| c.is_ascii_digit())
            && rb.get(1).is_some_and(|c| c.is_ascii_digit()))
        {
            return false;
        }
        let ss: u32 = r[0..2].parse().unwrap_or(99);
        if ss > 60 {
            return false;
        }
        rest = &r[2..];
        if let Some(r) = rest.strip_prefix('.') {
            let n = r.bytes().take_while(|c| c.is_ascii_digit()).count();
            if n == 0 {
                return false;
            }
            rest = &r[n..];
        }
    }
    if rest.is_empty() || rest == "Z" {
        return true;
    }
    // +/-HH:MM or +/-HHMM or +/-HH offset.
    let rb = rest.as_bytes();
    if rb[0] != b'+' && rb[0] != b'-' {
        return false;
    }
    let off = &rest[1..];
    let parts: Vec<&str> = off.split(':').collect();
    // Wave152: offsets up to +23:59 accepted; real UTC offsets
    // are [-12:00, +14:00].
    let limit = if rb[0] == b'+' { 14 * 60 } else { 12 * 60 };
    match parts.len() {
        1 => {
            (off.len() == 2 || off.len() == 4)
                && off.bytes().all(|c| c.is_ascii_digit())
                && off[..2].parse::<u32>().unwrap_or(99) * 60
                    + if off.len() == 2 {
                        0
                    } else {
                        off[2..].parse::<u32>().unwrap_or(99)
                    }
                    <= limit
                && (off.len() == 2 || off[2..].parse::<u32>().unwrap_or(99) <= 59)
        }
        2 => {
            parts[0].len() == 2
                && parts[1].len() == 2
                && parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit()))
                && parts[0].parse::<u32>().unwrap_or(99) * 60
                    + parts[1].parse::<u32>().unwrap_or(99)
                    <= limit
                && parts[1].parse::<u32>().unwrap_or(99) <= 59
        }
        _ => false,
    }
}
fn sort_key(ts: &str) -> (i64, String) {
    // True chronological key: UTC offset applied (raw string sort
    // ignored it, and put space-separated before T-separated times).
    let days = {
        let (y, m, d) = (
            ts[..4].parse::<i64>().unwrap_or(0),
            ts[5..7].parse::<i64>().unwrap_or(1),
            ts[8..10].parse::<i64>().unwrap_or(1),
        );
        // Days-from-civil (Howard Hinnant's algorithm).
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    if ts.len() <= 10 {
        return (days * 86400, String::new());
    }
    let time = &ts[11..];
    let hh: i64 = time[..2].parse().unwrap_or(0);
    let mm: i64 = time[3..5].parse().unwrap_or(0);
    let mut rest = &time[5..];
    let mut ss: i64 = 0;
    let mut frac = String::new();
    if let Some(r) = rest.strip_prefix(':') {
        ss = r[..2].parse().unwrap_or(0);
        rest = &r[2..];
        if let Some(r) = rest.strip_prefix('.') {
            let n = r.bytes().take_while(|c| c.is_ascii_digit()).count();
            frac = r[..n].to_string();
            rest = &r[n..];
        }
    }
    let mut offset: i64 = 0;
    if rest.len() > 1 {
        let sign: i64 = if rest.starts_with('-') { -1 } else { 1 };
        let off = rest[1..].replace(':', "");
        let oh: i64 = off[..2].parse().unwrap_or(0);
        let om: i64 = if off.len() >= 4 {
            off[2..4].parse().unwrap_or(0)
        } else {
            0
        };
        offset = sign * (oh * 3600 + om * 60);
    }
    // Fraction compared digitwise: pad right so .5 > .25 and > none.
    while frac.len() < 12 {
        frac.push('0');
    }
    (days * 86400 + hh * 3600 + mm * 60 + ss - offset, frac)
}
fn valid_date(ts: &str) -> bool {
    let b = ts.as_bytes();
    b.len() >= 10 && valid_month(ts) && b[7] == b'-'
}
fn row_score(r: &Value) -> Result<i64, OrganelleError> {
    let v = field(r, "score")?;
    v.as_i64()
        .filter(|n| (-100_000..=100_000).contains(n))
        .ok_or_else(|| {
            err(format!(
                "score must be an integer in [-100000, 100000], got {}",
                shape(v)
            ))
        })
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
        "counts" => {
            check_fields(input, &["text"])?;
            let c = counts(&capped_text(input, "text")?);
            let (s, label) = score(&c)?;
            Ok(serde_json::json!({"counts": c, "score": s, "label": label}))
        }
        "score" => {
            check_fields(input, &["counts"])?;
            let (s, label) = score(field(input, "counts")?)?;
            Ok(serde_json::json!({"score": s, "label": label}))
        }
        "excerpt" => {
            check_fields(input, &["text", "n"])?;
            // Optional first: mistyped n was masked by malformed text.
            let n = match input.get("n") {
                None => 260usize,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (0..=100_000).contains(n))
                    .map(|n| n as usize)
                    .ok_or_else(|| {
                        err(format!(
                            "n must be an integer in [0, 100000], got {}",
                            shape(v)
                        ))
                    })?,
            };
            let text = capped_text(input, "text")?;
            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            Ok(serde_json::json!({"excerpt": grapheme_take(&collapsed, n)}))
        }
        "monthly" => {
            check_fields(input, &["rows"])?;
            let mut buckets: std::collections::BTreeMap<String, Vec<i64>> = Default::default();
            for r in rows_of(input)? {
                let key = match r.get("occurred_at") {
                    None => "unknown".into(),
                    Some(v) if v.is_null() => "unknown".into(),
                    Some(v) => {
                        let ts = v.as_str().ok_or_else(|| {
                            err(format!("occurred_at must be a string, got {}", shape(v)))
                        })?;
                        if !valid_month(ts) {
                            return Err(err("occurred_at must be YYYY-MM..."));
                        }
                        ts.chars().take(7).collect::<String>()
                    }
                };
                buckets.entry(key).or_default().push(row_score(r)?);
            }
            let out: Vec<Value> = buckets
                .iter()
                .map(|(k, v)| {
                    let mut sorted = v.clone();
                    sorted.sort();
                    let m = sorted.len() / 2;
                    let median = if sorted.len() % 2 == 1 {
                        sorted[m] as f64
                    } else {
                        (sorted[m - 1] as i128 + sorted[m] as i128) as f64 / 2.0
                    };
                    serde_json::json!({"month": k, "n": v.len(),
                    "avg_score": py_round(
                        v.iter().map(|x| *x as i128).sum::<i128>() as f64 / v.len() as f64, 2),
                    "median_score": median })
                })
                .collect();
            Ok(serde_json::json!({"months": out}))
        }
        "compare_halves" => {
            check_fields(input, &["rows"])?;
            let rows = rows_of(input)?;
            let mut dated: Vec<(&Value, i64)> = Vec::new();
            for r in rows {
                match r.get("occurred_at") {
                    None | Some(Value::Null) => {
                        // Mistyped-but-present score in an undated row
                        // was silently ignored (monthly validates all).
                        if r.get("score").is_some() {
                            row_score(r)?;
                        }
                        continue;
                    }
                    Some(v) => {
                        if !v.as_str().is_some_and(valid_date) {
                            return Err(err("occurred_at must be YYYY-MM-DD..."));
                        }
                        dated.push((r, row_score(r)?));
                    }
                }
            }
            dated.sort_by(|a, b| {
                sort_key(a.0["occurred_at"].as_str().unwrap_or(""))
                    .cmp(&sort_key(b.0["occurred_at"].as_str().unwrap_or("")))
            });
            if dated.len() < 2 {
                return Ok(serde_json::json!({"available": false,
                    "reason": "need at least two dated decision signals"}));
            }
            let half = dated.len() / 2;
            let avg = |rs: &[(&Value, i64)]| {
                rs.iter().map(|r| r.1 as i128).sum::<i128>() as f64 / rs.len() as f64
            };
            let (early, late) = (avg(&dated[..half]), avg(&dated[half..]));
            let delta = late - early;
            Ok(serde_json::json!({"available": true,
                "early_n": half, "late_n": dated.len() - half,
                "early_avg_score": py_round(early, 2),
                "late_avg_score": py_round(late, 2),
                "delta": py_round(delta, 2),
                "interpretation": if delta > 500.0 {
                    "better_decision_hygiene_signal"
                } else if delta.abs() <= 500.0 { "roughly_flat" }
                else { "more_strained_late_signal" } }))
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
        name: "decision-hygiene".to_string(),
        codon: "dh".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference decision hygiene organelle (ALGOS decision_hygiene.py port); text <=1000000 chars no invisible format characters; counts values integer in [0, 1000000000]; occurred_at UTC offset in [-12:00, +14:00]; n integer in [0, 100000]"
            .to_string(),
        contracts: vec![
            Contract {
                op: "counts".to_string(),
                description: "Regex feature counts + score/label (composition)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "score".to_string(),
                description: "Score from feature counts".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["counts"],"properties":{"counts":{"type":"object","additionalProperties":false,"properties":{"evidence_count":{"type":"integer","minimum":0,"maximum":1000000000},"planning_count":{"type":"integer","minimum":0,"maximum":1000000000},"delay_count":{"type":"integer","minimum":0,"maximum":1000000000},"support_count":{"type":"integer","minimum":0,"maximum":1000000000},"boundary_count":{"type":"integer","minimum":0,"maximum":1000000000},"outcome_count":{"type":"integer","minimum":0,"maximum":1000000000},"impulsive_count":{"type":"integer","minimum":0,"maximum":1000000000},"scarcity_count":{"type":"integer","minimum":0,"maximum":1000000000},"risk_count":{"type":"integer","minimum":0,"maximum":1000000000}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "excerpt".to_string(),
                description: "Whitespace-collapsed excerpt".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"n":{"type":"integer","minimum":0,"maximum":100000,"default":260}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "monthly".to_string(),
                description: "Monthly score buckets".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["rows"],"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "compare_halves".to_string(),
                description: "Early vs late score comparison".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["rows"],"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object"}}}}),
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
