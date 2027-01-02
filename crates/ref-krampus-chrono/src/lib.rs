//! ref-krampus-chrono (codon `kh`) — exact port of
//! remote-migrations/diogenes/ALGOS/krampus_chrono.py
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
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| {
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

// Civil-date <-> epoch conversion (Howard Hinnant algorithms).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
fn valid_date(y: i64, m: i64, d: i64) -> bool {
    if !(1..=12).contains(&m) || d < 1 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    d <= dim[(m - 1) as usize]
}
fn epoch_to_iso(epoch: f64) -> String {
    let secs = epoch.floor() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}
fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
const MONTH_ALT: &str = r"Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:t|tember)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?";
fn month_name_re() -> regex::Regex {
    // Wave150: Sept abbreviation and day-first forms (5 Jan 2026)
    // were missed whole by both parse and candidate extraction.
    regex::Regex::new(&format!(
        r"(?i)\b(?:(?:{MONTH_ALT})\.?\s+[0-3]?\d(?:st|nd|rd|th)?,?\s+(?:20|19)\d{{2}}|[0-3]?\d(?:st|nd|rd|th)?\s+(?:{MONTH_ALT})\.?\s+(?:20|19)\d{{2}})\b"
    ))
    .unwrap()
}
fn parse_loose(raw: &str) -> Option<f64> {
    let text = normalize_ws(
        raw.trim()
            .trim_matches(|c| matches!(c, '\'' | '"' | '`' | '[' | ']' | '(' | ')')),
    );
    if text.is_empty() {
        return None;
    }
    // Anchored: parse is whole-string; embedded month dates are for
    // candidates() text search, which passes the matched substring.
    // Ordinal suffix must agree with the day (Jan 5st is not a date).
    let month_first = regex::Regex::new(&format!(
        r"(?i)^({MONTH_ALT})\.?\s+([0-3]?\d)(st|nd|rd|th)?,?\s+((?:20|19)\d{{2}})$"
    ))
    .unwrap();
    let day_first = regex::Regex::new(&format!(
        r"(?i)^([0-3]?\d)(st|nd|rd|th)?\s+({MONTH_ALT})\.?\s+((?:20|19)\d{{2}})$"
    ))
    .unwrap();
    let month_parts = month_first
        .captures(&text)
        .map(|c| {
            (
                c[1].to_string(),
                c[2].to_string(),
                c.get(3).map(|s| s.as_str().to_string()),
                c[4].to_string(),
            )
        })
        .or_else(|| {
            day_first.captures(&text).map(|c| {
                (
                    c[3].to_string(),
                    c[1].to_string(),
                    c.get(2).map(|s| s.as_str().to_string()),
                    c[4].to_string(),
                )
            })
        });
    if let Some((mname_raw, day_raw, suffix, year_raw)) = month_parts {
        let day: i64 = day_raw.parse().unwrap_or(0);
        let want = match day {
            1 | 21 | 31 => "st",
            2 | 22 => "nd",
            3 | 23 => "rd",
            _ => "th",
        };
        if suffix.is_some_and(|s| s.to_lowercase() != want) {
            return None;
        }
        let months = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        let mname = mname_raw.to_lowercase();
        let m = months.iter().position(|&x| x == &mname[..3])? as i64 + 1;
        let (y, d) = (year_raw.parse::<i64>().ok()?, day);
        if !valid_date(y, m, d) {
            return None;
        }
        return Some(days_from_civil(y, m, d) as f64 * 86400.0);
    }
    let mut cleaned = text.replace(['_', '/'], "-");
    let subs: [(&str, &str); 3] = [
        (
            r"^((?:20|19)\d{2}-\d{1,2}-\d{1,2})-(\d{2})(\d{2})(\d{2})$",
            "${1}T$2:$3:$4",
        ),
        (
            r"^((?:20|19)\d{2}-\d{1,2}-\d{1,2})-(\d{2})(\d{2})$",
            "${1}T$2:$3",
        ),
        (
            r"^((?:20|19)\d{2}-\d{1,2}-\d{1,2})\s+(\d{2})(\d{2})(\d{2})$",
            "${1}T$2:$3:$4",
        ),
    ];
    for (pat, rep) in subs {
        cleaned = regex::Regex::new(pat)
            .unwrap()
            .replace(&cleaned, rep)
            .into_owned();
    }
    cleaned = cleaned.replace(' ', "T");
    if regex::Regex::new(r"^(?:20|19)\d{2}-\d{1,2}-\d{1,2}T\d{1,2}:?\d{2}(?::?\d{2})?")
        .unwrap()
        .is_match(&cleaned)
    {
        cleaned = regex::Regex::new(r"T(\d{1,2})(\d{2})(\d{2})(Z|[+-]\d{2}:?\d{2})?$")
            .unwrap()
            .replace(&cleaned, "T$1:$2:$3${4}")
            .into_owned();
        cleaned = regex::Regex::new(r"T(\d{1,2})(\d{2})(Z|[+-]\d{2}:?\d{2})?$")
            .unwrap()
            .replace(&cleaned, "T$1:$2${3}")
            .into_owned();
    }
    // fromisoformat subset: YYYY-MM-DD[THH:MM[:SS[.frac]]][offset]
    let cap = regex::Regex::new(
        r"^((?:20|19)\d{2})-(\d{1,2})-(\d{1,2})(?:T(\d{1,2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?)?(Z|[+-]\d{2}:?\d{2})?$")
        .unwrap().captures(&cleaned)?;
    let (y, mo, d) = (
        cap[1].parse::<i64>().ok()?,
        cap[2].parse::<i64>().ok()?,
        cap[3].parse::<i64>().ok()?,
    );
    if !valid_date(y, mo, d) {
        return None;
    }
    let (hh, mm, ss) = (
        cap.get(4)
            .map(|m| m.as_str().parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
        cap.get(5)
            .map(|m| m.as_str().parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
        cap.get(6)
            .map(|m| m.as_str().parse::<i64>().unwrap_or(0))
            .unwrap_or(0),
    );
    if hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    let frac: f64 = cap
        .get(7)
        .map(|m| format!("0.{}", m.as_str()).parse().unwrap_or(0.0))
        .unwrap_or(0.0);
    let mut epoch =
        days_from_civil(y, mo, d) as f64 * 86400.0 + (hh * 3600 + mm * 60 + ss) as f64 + frac;
    if cap.get(8).is_some() && cap.get(4).is_none() {
        // Offset/Z on a date-only value is not an instant.
        return None;
    }
    if let Some(off) = cap.get(8) {
        let o = off.as_str();
        if o != "Z" {
            let sign = if o.starts_with('-') { -1.0 } else { 1.0 };
            let digits: String = o[1..].chars().filter(|c| c.is_ascii_digit()).collect();
            let oh: f64 = digits[..2].parse().unwrap_or(0.0);
            let om: f64 = digits[2..].parse().unwrap_or(0.0);
            if oh > 14.0 || om > 59.0 || (oh == 14.0 && om > 0.0) {
                return None;
            }
            epoch -= sign * (oh * 3600.0 + om * 60.0);
        }
    }
    Some(epoch)
}
#[derive(Clone)]
struct Cand {
    epoch: f64,
    source: String,
    raw: String,
    priority: i64,
    conf: i64,
}
fn cand_json(c: &Cand) -> Value {
    serde_json::json!({"timestamp_epoch": c.epoch, "iso": epoch_to_iso(c.epoch),
        "source": c.source, "raw": c.raw, "priority": c.priority,
        "confidence_bps": c.conf})
}
fn candidates(
    path: &str,
    text_sample: &str,
    mtime: Option<f64>,
    birthtime: Option<f64>,
) -> Vec<Cand> {
    let mut out: Vec<Cand> = Vec::new();
    let add = |out: &mut Vec<Cand>, source: &str, raw: &str, priority: i64, conf: i64| {
        if let Some(epoch) = parse_loose(raw) {
            out.push(Cand {
                epoch,
                source: source.into(),
                raw: raw.into(),
                priority,
                conf,
            });
        }
    };
    let sample: String = text_sample.chars().take(256_000).collect();
    let fm = regex::Regex::new(r"(?im)^\s*(?:date|created|created_at|created at|generated|timestamp|time|filed|updated|modified)\s*[:=]\s*[\x22']?((?:20|19)\d{2}[-_/]\d{1,2}[-_/]\d{1,2}(?:[T\s_]\d{1,2}:?\d{2}(?::?\d{2})?(?:\s?(?:Z|[+-]\d{2}:?\d{2}))?)?)").unwrap();
    for c in fm.captures_iter(&sample) {
        add(&mut out, "content_frontmatter", &c[1], 10, 9500);
        if out.len() >= 8 {
            break;
        }
    }
    // Python lookarounds (?<!\d)/(?!\d) emulated by boundary checks.
    let bounded = |s: &str, start: usize, end: usize| {
        let before_ok = start == 0 || !s[..start].chars().last().unwrap().is_ascii_digit();
        let after_ok = end >= s.len() || !s[end..].chars().next().unwrap().is_ascii_digit();
        before_ok && after_ok
    };
    let path_iso = regex::Regex::new(
        r"((?:20|19)\d{2}[-_/]\d{1,2}[-_/]\d{1,2}(?:[T\s_-]\d{1,2}:?\d{2}(?::?\d{2})?)?)",
    )
    .unwrap();
    let has_time_re = regex::Regex::new(r"[T\s_-]\d{1,2}:?\d{2}").unwrap();
    for c in path_iso.captures_iter(path) {
        let m = c.get(1).unwrap();
        if !bounded(path, m.start(), m.end()) {
            continue;
        }
        let raw = m.as_str();
        let has_time = has_time_re.is_match(raw);
        add(
            &mut out,
            "path_iso",
            raw,
            if has_time { 20 } else { 32 },
            if has_time { 8800 } else { 8200 },
        );
    }
    let compact =
        regex::Regex::new(r"((?:20|19)\d{2})(\d{2})(\d{2})(?:[T_-]?(\d{2})(\d{2})(\d{2})?)?Z?")
            .unwrap();
    for c in compact.captures_iter(path) {
        let m = c.get(0).unwrap();
        if !bounded(path, m.start(), m.end()) {
            continue;
        }
        let (y, mo, day) = (&c[1], &c[2], &c[3]);
        let (hh, mm, ss) = (c.get(4), c.get(5), c.get(6));
        let raw = if let (Some(h), Some(mi)) = (hh, mm) {
            format!(
                "{y}-{mo}-{day}T{}:{}:{}",
                h.as_str(),
                mi.as_str(),
                ss.map(|s| s.as_str()).unwrap_or("00")
            )
        } else {
            format!("{y}-{mo}-{day}")
        };
        let timed = hh.is_some() && mm.is_some();
        add(
            &mut out,
            "path_compact",
            &raw,
            if timed { 22 } else { 33 },
            if timed { 8500 } else { 8000 },
        );
    }
    let inline = regex::Regex::new(r"\b((?:20|19)\d{2}[-_/]\d{1,2}[-_/]\d{1,2}(?:[T\s_]\d{1,2}:?\d{2}(?::?\d{2})?(?:\s?(?:Z|[+-]\d{2}:?\d{2}))?)?)\b").unwrap();
    for c in inline.captures_iter(&sample) {
        let raw = &c[1];
        let has_time = has_time_re.is_match(raw);
        add(
            &mut out,
            "content_inline_iso",
            raw,
            if has_time { 28 } else { 30 },
            7200,
        );
        if out.len() >= 64 {
            break;
        }
    }
    for c in month_name_re().find_iter(&sample) {
        add(&mut out, "content_month_name", c.as_str(), 35, 6200);
        if out.len() >= 96 {
            break;
        }
    }
    if let Some(b) = birthtime {
        if b > 0.0 {
            out.push(Cand {
                epoch: b,
                source: "os_birthtime".into(),
                raw: format!("{b}"),
                priority: 80,
                conf: 5000,
            });
        }
    }
    if let Some(mt) = mtime {
        out.push(Cand {
            epoch: mt,
            source: "os_mtime".into(),
            raw: format!("{mt}"),
            priority: 90,
            conf: 3500,
        });
    }
    out
}
fn circadian(timestamps: &[f64], bins: usize, sigma: f64) -> Result<Vec<f64>, OrganelleError> {
    if bins == 0 {
        return Err(err("bins must be positive"));
    }
    if !(sigma > 0.0 && sigma <= 100.0) {
        return Err(err("sigma must be in (0, 100]"));
    }
    if bins > 100_000 || bins.saturating_mul((8.0 * sigma) as usize + 1) > 20_000_000 {
        return Err(err("circadian work out of range"));
    }
    if timestamps.is_empty() {
        return Ok(vec![0.0; bins]);
    }
    let mut counts = vec![0.0; bins];
    for &ts in timestamps {
        let rem = ts.rem_euclid(86400.0);
        let minutes = rem / 60.0;
        let idx =
            ((minutes / (1440.0 / bins as f64)).floor() as i64).clamp(0, bins as i64 - 1) as usize;
        counts[idx] += 1.0;
    }
    // scipy gaussian_filter1d(mode="wrap") on tripled counts, truncate=4.
    let radius = (4.0 * sigma + 0.5) as i64;
    let mut weights: Vec<f64> = (-radius..=radius)
        .map(|x| (-0.5 / (sigma * sigma) * (x * x) as f64).exp())
        .collect();
    let wsum: f64 = weights.iter().sum();
    for w in weights.iter_mut() {
        *w /= wsum;
    }
    let tripled: Vec<f64> = counts
        .iter()
        .chain(&counts)
        .chain(&counts)
        .copied()
        .collect();
    let mut smooth = vec![0.0; bins];
    for (i, slot) in smooth.iter_mut().enumerate() {
        let center = bins + i;
        let mut acc = 0.0;
        for (wi, &w) in weights.iter().enumerate() {
            let pos = center as i64 + (wi as i64 - radius);
            acc += w * tripled[pos.rem_euclid(tripled.len() as i64) as usize];
        }
        *slot = acc;
    }
    let min = smooth.iter().copied().fold(f64::INFINITY, f64::min);
    let max = smooth.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = max - min;
    Ok(smooth
        .iter()
        .map(|v| (v - min) / if span != 0.0 { span } else { 1.0 })
        .collect())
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
fn opt_bins(input: &Value) -> Result<usize, OrganelleError> {
    match input.get("bins") {
        None => Ok(48),
        Some(v) => {
            let b = v.as_u64().ok_or_else(|| {
                err(format!(
                    "bins must be a non-negative integer, got {}",
                    shape(v)
                ))
            })?;
            if b > 100_000 {
                return Err(err("bins out of range"));
            }
            Ok(b as usize)
        }
    }
}
fn opt_os_time(input: &Value, key: &str) -> Result<Option<f64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            let t = v
                .as_f64()
                .filter(|t| t.is_finite() && (0.0..=253_402_300_800.0).contains(t))
                .ok_or_else(|| {
                    err(format!(
                        "{key} must be epoch seconds in [0, 253402300800], got {}",
                        shape(v)
                    ))
                })?;
            Ok(Some(if t == 0.0 { 0.0 } else { t }))
        }
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "parse" => {
            check_fields(input, &["raw"])?;
            let raw = text_of(input, "raw")?;
            if raw.len() > 4096 {
                return Err(err("raw too long"));
            }
            match parse_loose(&raw) {
                Some(e) => Ok(serde_json::json!({"epoch": e, "iso": epoch_to_iso(e)})),
                None => Ok(serde_json::json!({"epoch": Value::Null, "iso": Value::Null})),
            }
        }
        "candidates" | "file_date" => {
            check_fields(input, &["path", "text", "mtime", "birthtime"])?;
            let path = text_of(input, "path")?;
            if path.len() > 4096 || path.chars().any(is_invisible) {
                return Err(err("path too long or contains controls/invisibles"));
            }
            let mtime = opt_os_time(input, "mtime")?;
            let birthtime = opt_os_time(input, "birthtime")?;
            let text = match input.get("text") {
                None => "",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("text must be a string, got {}", shape(v))))?,
            };
            if text.chars().count() > 1_000_000 {
                return Err(err("text too long"));
            }
            let cands = candidates(&path, text, mtime, birthtime);
            if op == "candidates" {
                return Ok(serde_json::json!({"candidates":
                    cands.iter().map(cand_json).collect::<Vec<_>>()}));
            }
            if cands.is_empty() {
                return Ok(serde_json::json!({"timestamp_epoch": 0.0,
                    "iso": "1970-01-01T00:00:00Z", "source": "missing",
                    "raw": "", "confidence_bps": 0}));
            }
            let mut sorted = cands.clone();
            sorted.sort_by(|a, b| {
                (a.priority, a.epoch)
                    .partial_cmp(&(b.priority, b.epoch))
                    .unwrap()
            });
            let best = &sorted[0];
            Ok(serde_json::json!({"timestamp_epoch": best.epoch,
                "iso": epoch_to_iso(best.epoch), "source": best.source,
                "raw": best.raw, "confidence_bps": best.conf,
                "candidate_count": cands.len()}))
        }
        "circadian" => {
            check_fields(input, &["timestamps", "bins", "sigma"])?;
            let bins = opt_bins(input)?;
            let sigma = num_or(input, "sigma", 1.35)?;
            let ts = f64_list_named(field(input, "timestamps")?, "timestamps")?;
            if ts.len() > 100_000 {
                return Err(err("timestamps too long"));
            }
            Ok(serde_json::json!({"curve": circadian(&ts, bins, sigma)?}))
        }
        "circadian_match" => {
            check_fields(input, &["a_times", "b_times", "bins", "dead_quantile"])?;
            let bins = opt_bins(input)?;
            if bins < 2 {
                return Err(err("bins must be >= 2 for circadian_match"));
            }
            let dq = num_or(input, "dead_quantile", 0.30)?;
            if !(0.0..=1.0).contains(&dq) {
                return Err(err("dead_quantile must be in [0, 1]"));
            }
            let a_times = f64_list_named(field(input, "a_times")?, "a_times")?;
            let b_times = f64_list_named(field(input, "b_times")?, "b_times")?;
            if a_times.is_empty() || b_times.is_empty() {
                return Err(err("a_times and b_times must be non-empty"));
            }
            if a_times.len() > 100_000 || b_times.len() > 100_000 {
                return Err(err("times too long"));
            }
            let a = circadian(&a_times, bins, 1.35)?;
            let b = circadian(&b_times, bins, 1.35)?;
            let (ma, mb) = (
                a.iter().sum::<f64>() / bins as f64,
                b.iter().sum::<f64>() / bins as f64,
            );
            let (va, vb) = (
                a.iter().map(|x| (x - ma).powi(2)).sum::<f64>(),
                b.iter().map(|x| (x - mb).powi(2)).sum::<f64>(),
            );
            let corr = if va == 0.0 || vb == 0.0 {
                0.0
            } else {
                a.iter()
                    .zip(&b)
                    .map(|(x, y)| (x - ma) * (y - mb))
                    .sum::<f64>()
                    / (va * vb).sqrt()
            };
            let quantile = |v: &[f64], q: f64| {
                let mut s = v.to_vec();
                s.sort_by(|x, y| x.partial_cmp(y).unwrap());
                let pos = q * (s.len() - 1) as f64;
                let lo = pos.floor() as usize;
                let hi = pos.ceil() as usize;
                s[lo] + (s[hi] - s[lo]) * (pos - lo as f64)
            };
            let (qa, qb) = (quantile(&a, dq), quantile(&b, dq));
            let dead_a: Vec<bool> = a.iter().map(|x| *x <= qa).collect();
            let dead_b: Vec<bool> = b.iter().map(|x| *x <= qb).collect();
            let inter = dead_a
                .iter()
                .zip(&dead_b)
                .filter(|(x, y)| **x && **y)
                .count() as f64;
            let union = dead_a
                .iter()
                .zip(&dead_b)
                .filter(|(x, y)| **x || **y)
                .count() as f64;
            let overlap = inter / union.max(1.0);
            let score = (100.0 * (0.68 * ((corr + 1.0) / 2.0) + 0.32 * overlap)).clamp(0.0, 100.0);
            Ok(serde_json::json!({"curve_a": a, "curve_b": b,
                "dead_mask_a": dead_a, "dead_mask_b": dead_b,
                "pearson_r": corr, "dead_zone_overlap": overlap, "score": score}))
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
        name: "krampus-chrono".to_string(),
        codon: "kh".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Krampus chrono date extraction organelle (ALGOS krampus_chrono.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "parse".to_string(),
                description: "Parse loose datetime to UTC epoch/iso; raw capped 4096 bytes; years 1900..=2099; month names incl Sept and day-first forms; ordinal suffix must agree; offset magnitude <= 14:00".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["raw"],"properties":{"raw":{"type":"string","maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "candidates".to_string(),
                description: "Date candidates from path+text (OS times supplied); path capped 4096 bytes no invisible/control; text capped 1000000 chars; mtime birthtime epoch seconds in [0, 253402300800]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["path"],"properties":{"path":{"type":"string","maxLength":4096},"text":{"type":"string","maxLength":1000000},"mtime":{"type":"number","minimum":0,"maximum":253402300800i64},"birthtime":{"type":"number","minimum":0,"maximum":253402300800i64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "file_date".to_string(),
                description: "Best date candidate by priority then earliest epoch; path capped 4096 bytes no invisible/control; text capped 1000000 chars; mtime birthtime epoch seconds in [0, 253402300800]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["path"],"properties":{"path":{"type":"string","maxLength":4096},"text":{"type":"string","maxLength":1000000},"mtime":{"type":"number","minimum":0,"maximum":253402300800i64},"birthtime":{"type":"number","minimum":0,"maximum":253402300800i64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "circadian".to_string(),
                description: "Normalized circadian activity curve; timestamps capped 100000 finite integers within 2^53; bins in [1, 100000] default 48; sigma in (0, 100] default 1.35".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["timestamps"],"properties":{"timestamps":{"type":"array","items":{"type":"number"},"maxItems":100000},"bins":{"type":"integer","minimum":1,"maximum":100000,"default":48},"sigma":{"type":"number","minimum":0,"default":1.35}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "circadian_match".to_string(),
                description: "Circadian match metrics; a_times b_times non-empty capped 100000; bins in [2, 100000] default 48; dead_quantile in [0, 1] default 0.3".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a_times","b_times"],"properties":{"a_times":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":100000},"b_times":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":100000},"bins":{"type":"integer","minimum":2,"maximum":100000,"default":48},"dead_quantile":{"type":"number","minimum":0,"maximum":1,"default":0.3}}}),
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
