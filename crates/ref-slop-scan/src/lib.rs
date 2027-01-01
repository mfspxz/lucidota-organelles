//! Deterministic slop scanner. Pure functions over text; no LLM, no network,
//! no clock, no randomness. Same input -> same findings, byte for byte.
//! Rules distilled from anti-ai-slop / frontend-design / Vercel guidelines /
//! Impeccable-class checkable tells. Generative judgment (taste, opinion,
//! specificity quality) is NOT here: labelled UNKNOWN, left to humans/LLM.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warn,
    Fail,
}
impl Severity {
    pub fn weight(self) -> u32 {
        match self {
            Self::Info => 1,
            Self::Warn => 3,
            Self::Fail => 6,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    pub severity: Severity,
    pub line: usize,
    pub evidence: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub score: u32,
}
impl Report {
    /// 0 clean .. capped 30, mirroring anti-ai-slop rubric scale.
    pub fn band(&self) -> &'static str {
        match self.score {
            0..=7 => "strong",
            8..=15 => "workable",
            16..=23 => "slop",
            _ => "pure-slop",
        }
    }
    pub fn to_json(&self) -> String {
        let mut s = format!(
            "{{\"score\":{},\"band\":\"{}\",\"findings\":[",
            self.score,
            self.band()
        );
        for (i, f) in self.findings.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"rule\":\"{}\",\"severity\":\"{}\",\"line\":{},\"evidence\":\"{}\"}}",
                f.rule,
                f.severity.as_str(),
                f.line,
                esc(&f.evidence)
            ));
        }
        s.push_str("]}");
        s
    }
}
pub fn esc(s: &str) -> String {
    // Lossless JSON string escaping (control chars were replaced by
    // spaces, corrupting evidence and hiding tabs/CRs).
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
fn has_word_token(lower: &str, word: &str) -> bool {
    // Wave142: ASCII-only split made "free\u{e9}" contain token "free".
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|t| t == word)
}
fn count_token(l: &str, needle: &str) -> usize {
    // Wave142: substring counts fired inside longer class names
    // ("rounded-2xlx", "xrounded-2xl").
    let mut n = 0;
    let mut i = 0;
    while let Some(pos) = l[i..].find(needle) {
        let start = i + pos;
        let end = start + needle.len();
        let prev_ok = start == 0 || !l[..start].chars().next_back().unwrap().is_alphanumeric();
        let next_ok = end >= l.len() || !l[end..].chars().next().unwrap().is_alphanumeric();
        if prev_ok && next_ok {
            n += 1;
        }
        i = start + 1;
    }
    n
}
fn contains_phrase(l: &str, phrase: &str) -> bool {
    // Word-boundary phrase match: "trusted by" inside "distrusted by"
    // is not a trusted-by strip.
    let mut i = 0;
    while let Some(pos) = l[i..].find(phrase) {
        let start = i + pos;
        let end = start + phrase.len();
        let prev_ok = start == 0 || !l[..start].chars().next_back().unwrap().is_alphanumeric();
        let next_ok = end >= l.len() || !l[end..].chars().next().unwrap().is_alphanumeric();
        if prev_ok && next_ok {
            return true;
        }
        i = start + 1;
    }
    false
}
fn directive_value<'a>(l: &'a str, name: &str) -> Option<&'a str> {
    // `name = value` with optional spacing; value is the next token.
    let mut i = 0;
    while let Some(pos) = l[i..].find(name) {
        let start = i + pos;
        let prev_ok = start == 0
            || !matches!(l[..start].chars().next_back().unwrap(), c if c.is_ascii_alphanumeric() || c == '-');
        if prev_ok {
            let rest = l[start + name.len()..].trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-')))
                    .unwrap_or(rest.len());
                return Some(&rest[..end]);
            }
        }
        i = start + name.len();
    }
    None
}
fn zoom_disabled(l: &str) -> bool {
    // Parsed values, not prefixes: maximum-scale=10 keeps zoom, and
    // spaced directives (user-scalable = no) still disable it.
    matches!(directive_value(l, "user-scalable"), Some("no") | Some("0"))
        || directive_value(l, "maximum-scale")
            .and_then(|v| v.parse::<f64>().ok())
            .is_some_and(|v| v <= 1.0)
}
fn outline_removed(l: &str) -> bool {
    let mut i = 0;
    while let Some(pos) = l[i..].find("outline") {
        let start = i + pos;
        let prev_ok = start == 0
            || !matches!(l[..start].chars().next_back().unwrap(), c if c.is_ascii_alphanumeric() || c == '-');
        if prev_ok {
            let rest = &l[start + "outline".len()..];
            if let Some(after) = rest.strip_prefix("-none") {
                if !after
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    return true;
                }
            }
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix(':') {
                let rest = rest.trim_start();
                if let Some(after) = rest.strip_prefix("none") {
                    if !after
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-')
                    {
                        return true;
                    }
                }
                // Wave142: outline: 0 / 0px removes the outline too.
                let tok: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '%'))
                    .collect();
                let num = tok.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
                let zero = !num.is_empty()
                    && num.chars().all(|c| c == '0' || c == '.')
                    && num.contains('0');
                if tok == "0"
                    || (zero
                        && tok.len() > num.len()
                        && matches!(&tok[num.len()..], "px" | "em" | "rem" | "pt" | "%"))
                {
                    return true;
                }
            }
        }
        i = start + "outline".len();
    }
    false
}
fn has_100vh(l: &str) -> bool {
    // The 100vh unit itself: not 1100vh, and a 100dvh elsewhere on the
    // line does not suppress it.
    let mut i = 0;
    while let Some(pos) = l[i..].find("100vh") {
        let start = i + pos;
        let end = start + 5;
        // Wave142: identifier-embedded "my100vh" is not the CSS unit.
        let prev_ok = start == 0 || !l[..start].chars().next_back().unwrap().is_alphanumeric();
        let next_ok = end >= l.len() || !l[end..].chars().next().unwrap().is_alphanumeric();
        if prev_ok && next_ok {
            return true;
        }
        i = start + 1;
    }
    false
}
fn img_missing_alt(l: &str) -> bool {
    // `<img` must be a tag open (not `<image>`), and `alt` must be a
    // real attribute (not `data-alt=`); spaced `alt = "x"` counts.
    let bytes = l.as_bytes();
    let mut i = 0;
    while let Some(pos) = l[i..].find("<img") {
        let start = i + pos;
        let after = start + 4;
        if after < bytes.len()
            && (bytes[after].is_ascii_whitespace() || bytes[after] == b'/' || bytes[after] == b'>')
        {
            let tag = &l[start..tag_end(l, start)];
            let has_alt = attr_present(tag, "alt");
            if !has_alt {
                return true;
            }
        }
        i = start + 4;
    }
    false
}

fn tag_end(l: &str, start: usize) -> usize {
    // Wave114: a > inside a quoted attribute value does not end the tag.
    let b = l.as_bytes();
    let mut q: Option<u8> = None;
    let mut i = start;
    while i < b.len() {
        match q {
            Some(c) if b[i] == c => q = None,
            Some(_) => {}
            None if b[i] == b'"' || b[i] == b'\'' => q = Some(b[i]),
            None if b[i] == b'>' => return i,
            None => {}
        }
        i += 1;
    }
    l.len()
}
fn attr_present(tag: &str, name: &str) -> bool {
    // Real attribute only: whitespace boundary, not inside a quoted
    // value (title="x alt = y" is not an alt attribute).
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' || b[i] == b'\'' {
            let q = b[i];
            i += 1;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            i += 1;
            continue;
        }
        if tag[i..].starts_with(name) && i > 0 && b[i - 1].is_ascii_whitespace() {
            // Wave142: boolean attribute (<img alt src=..>) counts.
            let after = &tag[i + name.len()..];
            if after.is_empty()
                || after.starts_with(|c: char| c.is_ascii_whitespace() || c == '/' || c == '=')
            {
                return true;
            }
        }
        i += 1;
    }
    false
}
fn div_onclick(l: &str) -> bool {
    // Wave114: <divx>, data-onclick, and onclick as text all fired.
    let b = l.as_bytes();
    let mut i = 0;
    while let Some(pos) = l[i..].find("<div") {
        let start = i + pos;
        let after = start + 4;
        if after < b.len()
            && (b[after].is_ascii_whitespace() || b[after] == b'/' || b[after] == b'>')
            && attr_present(&l[start..tag_end(l, start)], "onclick")
        {
            return true;
        }
        i = start + 4;
    }
    false
}
fn has_tag(l: &str, tag: &str) -> bool {
    // Wave114: <htmlx>/<divx> are not html/div elements.
    let needle = format!("<{tag}");
    let b = l.as_bytes();
    let mut i = 0;
    while let Some(pos) = l[i..].find(&needle) {
        let after = i + pos + needle.len();
        if after >= b.len()
            || b[after].is_ascii_whitespace()
            || b[after] == b'/'
            || b[after] == b'>'
        {
            return true;
        }
        i += pos + needle.len();
    }
    false
}
fn positive_tabindex(l: &str) -> bool {
    let mut i = 0;
    while let Some(pos) = l[i..].find("tabindex") {
        let at = i + pos;
        // data-tabindex is not tabindex.
        if at > 0
            && matches!(l[..at].chars().next_back().unwrap(), c if c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            i = at + "tabindex".len();
            continue;
        }
        let start = at + "tabindex".len();
        let rest = l[start..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let rest = rest
                .strip_prefix('"')
                .or_else(|| rest.strip_prefix('\''))
                .unwrap_or(rest);
            let rest = rest.trim_start();
            let num: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '+')
                .collect();
            // Wave142: tabindex="1.5" is not a positive integer tabindex.
            let tail_ok = !rest[num.len()..]
                .chars()
                .next()
                .is_some_and(|c| c == '.' || c.is_ascii_alphanumeric());
            if tail_ok && num.parse::<i64>().is_ok_and(|v| v > 0) {
                return true;
            }
        }
        i = start;
    }
    false
}
fn generic_button_label(l: &str) -> bool {
    for label in ["submit", "click here", "learn more"] {
        let mut i = 0;
        while let Some(pos) = l[i..].find('>') {
            let rest = l[i + pos + 1..].trim_start();
            if let Some(after) = rest.strip_prefix(label) {
                if after.trim_start().starts_with('<') {
                    return true;
                }
            }
            i += pos + 1;
        }
    }
    false
}

const BUZZ: &[&str] = &[
    "seamlessly",
    "seamless integration",
    "effortlessly",
    "unlock the power",
    "unleash your potential",
    "revolutionize",
    "elevate your",
    "empower your",
    "in the fast-paced",
    "take your",
    "to the next level",
    "the future of",
    "game-changer",
    "game changer",
    "cutting-edge",
    "delve into",
    "leverage our",
    "harness the power",
    "transform your workflow",
    "ai-powered solutions",
    "supercharge",
    "turbocharge",
];
const GRADIENT: &[&str] = &[
    "from-purple",
    "to-blue",
    "from-indigo",
    "to-violet",
    "purple-500",
    "indigo-500",
    "linear-gradient(135deg, #667eea",
    "#8b5cf6",
    "#6366f1",
    "bg-gradient-to",
];
const EMOJI_ICONS: &[char] = &['🚀', '⚡', '🎯', '✨', '🔥', '💡', '🎨', '📈'];

fn push(r: &mut Vec<Finding>, rule: &'static str, sev: Severity, line: usize, ev: &str) {
    if r.len() >= 10_000 {
        return;
    }
    r.push(Finding {
        rule,
        severity: sev,
        line,
        evidence: ev.trim().chars().take(120).collect(),
    });
}

/// Scan one text blob (HTML/CSS/JSX/MD). Deterministic, line-ordered,
/// rule-order stable within a line.
pub fn scan(text: &str) -> Report {
    let lower = text.to_lowercase();
    let mut f: Vec<Finding> = Vec::new();
    let mut rounded = 0usize;
    let mut transition_all = 0usize;
    let mut em_dash = 0usize;
    let mut has_focus = false;
    let mut has_alt_missing = false;
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let l = line.to_lowercase();
        for g in GRADIENT {
            if l.contains(g) {
                push(&mut f, "purple-blue-gradient", Severity::Warn, n, line);
                break;
            }
        }
        if contains_phrase(&l, "backdrop-blur") || contains_phrase(&l, "backdrop-filter") {
            push(&mut f, "glassmorphism", Severity::Info, n, line);
        }
        rounded += count_token(&l, "rounded-2xl") + count_token(&l, "rounded-3xl");
        transition_all += count_token(&l, "transition-all");
        if contains_phrase(&l, "font-inter")
            || l.contains("'inter'")
            || l.contains("\"inter\"")
            || l.contains("font-family: inter")
        {
            push(&mut f, "default-font-inter", Severity::Info, n, line);
        }
        if line.chars().any(|c| EMOJI_ICONS.contains(&c)) {
            push(&mut f, "emoji-as-icon", Severity::Warn, n, line);
        }
        for b in BUZZ {
            // Wave114: substring match fired inside longer words
            // ("unseamlessly", "delve intox").
            if contains_phrase(&l, b) {
                push(&mut f, "buzzword-copy", Severity::Warn, n, line);
                break;
            }
        }
        if contains_phrase(&l, "lorem ipsum") {
            push(&mut f, "lorem-ipsum", Severity::Fail, n, line);
        }
        if contains_phrase(&l, "trusted by") {
            push(&mut f, "trusted-by-strip", Severity::Info, n, line);
        }
        if generic_button_label(&l) {
            push(&mut f, "generic-button-label", Severity::Warn, n, line);
        }
        if img_missing_alt(&l) {
            has_alt_missing = true;
            push(&mut f, "img-missing-alt", Severity::Fail, n, line);
        }
        if div_onclick(&l) {
            push(&mut f, "div-onclick", Severity::Fail, n, line);
        }
        if outline_removed(&l) {
            push(&mut f, "focus-outline-removed", Severity::Fail, n, line);
        }
        if l.contains(":focus") || l.contains("focus-visible") || l.contains("focus:ring") {
            has_focus = true;
        }
        if positive_tabindex(&l) {
            push(&mut f, "positive-tabindex", Severity::Warn, n, line);
        }
        em_dash += line.matches('—').count();
        if has_100vh(&l) {
            push(&mut f, "vh-not-dvh", Severity::Info, n, line);
        }
        if zoom_disabled(&l) {
            push(&mut f, "zoom-disabled", Severity::Fail, n, line);
        }
    }
    // Whole-document structural rules (line 0 = document scope).
    if rounded >= 4 {
        push(
            &mut f,
            "rounded-everywhere",
            Severity::Warn,
            0,
            &format!("{rounded} rounded-2xl/3xl uses"),
        );
    }
    if transition_all >= 3 {
        push(
            &mut f,
            "transition-all-everywhere",
            Severity::Warn,
            0,
            &format!("{transition_all} transition-all uses"),
        );
    }
    if em_dash >= 6 {
        push(
            &mut f,
            "em-dash-density",
            Severity::Info,
            0,
            &format!("{em_dash} em-dashes"),
        );
    }
    let is_html = has_tag(&lower, "html") || has_tag(&lower, "div") || has_tag(&lower, "section");
    if is_html && !has_focus {
        push(
            &mut f,
            "no-focus-style",
            Severity::Warn,
            0,
            "no :focus/focus-visible/focus:ring in document",
        );
    }
    if is_html && !lower.contains("viewport") && has_tag(&lower, "html") {
        push(
            &mut f,
            "missing-viewport",
            Severity::Fail,
            0,
            "<html> without viewport meta",
        );
    }
    if has_word_token(&lower, "pricing")
        && has_word_token(&lower, "enterprise")
        && has_word_token(&lower, "pro")
        && has_word_token(&lower, "free")
    {
        push(
            &mut f,
            "saas-pricing-tiers",
            Severity::Info,
            0,
            "Free/Pro/Enterprise pattern present",
        );
    }
    let _ = has_alt_missing;
    let score = f.iter().map(|x| x.severity.weight()).sum::<u32>().min(30);
    Report { findings: f, score }
}

/// WCAG contrast ratio, deterministic. Returns None on unparseable hex.
pub fn contrast_ratio(fg: &str, bg: &str) -> Option<f64> {
    fn lum(hex: &str) -> Option<f64> {
        let h = hex.trim();
        let h = h.strip_prefix('#').unwrap_or(h);
        // Exactly 6 ASCII hex digits; byte-slicing arbitrary UTF-8 of
        // length 6 used to panic on char boundaries.
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut v = [0f64; 3];
        for i in 0..3 {
            let c = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()? as f64 / 255.0;
            v[i] = if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
        }
        Some(0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2])
    }
    let (a, b) = (lum(fg)?, lum(bg)?);
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    Some((hi + 0.05) / (lo + 0.05))
}
pub fn contrast_ok(fg: &str, bg: &str, large: bool) -> Option<bool> {
    contrast_ratio(fg, bg).map(|r| r >= if large { 3.0 } else { 4.5 })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOP:&str="<html><head></head><body><div class=\"bg-gradient-to-r from-purple-500 to-blue-500 rounded-2xl backdrop-blur\" onclick=\"x()\">🚀 Seamlessly unlock the power to elevate your workflow — delve into cutting-edge AI-powered solutions</div><img src=\"a.png\"><button>Submit</button><p>Lorem ipsum</p></body></html>";
    const CLEAN:&str="<html><head><meta name=\"viewport\" content=\"width=device-width\"></head><body><main><h1>47 ops teams cut onboarding from 6 weeks to 3 days</h1><img src=\"shot.png\" alt=\"Dashboard\"><button>Import the CSV</button><style>a:focus-visible{outline:2px solid #000}</style></main></body></html>";
    #[test]
    fn slop_scores_high() {
        let r = scan(SLOP);
        assert!(r.score >= 16, "{} {:?}", r.score, r.findings);
        assert!(matches!(r.band(), "slop" | "pure-slop"));
    }
    #[test]
    fn clean_scores_low() {
        let r = scan(CLEAN);
        assert!(r.score <= 7, "{} {:?}", r.score, r.findings);
    }
    #[test]
    fn deterministic() {
        assert_eq!(scan(SLOP), scan(SLOP));
        assert_eq!(scan(SLOP).to_json(), scan(SLOP).to_json());
    }
    #[test]
    fn empty_is_clean() {
        assert_eq!(scan("").score, 0);
    }
    #[test]
    fn contrast_known() {
        let r = contrast_ratio("#000000", "#ffffff").unwrap();
        assert!((r - 21.0).abs() < 0.01);
        assert_eq!(contrast_ok("#777777", "#ffffff", false), Some(false));
        assert_eq!(contrast_ok("#000000", "#ffffff", false), Some(true));
        assert_eq!(contrast_ratio("red", "#fff"), None);
    }
    #[test]
    fn a11y_rules_fire() {
        let r = scan("<div onclick=\"x()\"><img src=a></div>");
        assert!(r.findings.iter().any(|f| f.rule == "div-onclick"));
        assert!(r.findings.iter().any(|f| f.rule == "img-missing-alt"));
    }
    #[test]
    fn json_escapes() {
        let r = scan("<p>\"seamlessly\"</p>");
        assert!(r.to_json().contains("\\\""));
    }
}
