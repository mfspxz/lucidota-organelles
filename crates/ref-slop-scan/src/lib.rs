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
fn esc(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '"' => vec!['\\', '"'],
            '\\' => vec!['\\', '\\'],
            '\n' => vec!['\\', 'n'],
            c if (c as u32) < 0x20 => vec![' '],
            c => vec![c],
        })
        .collect()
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
        if l.contains("backdrop-blur") || l.contains("backdrop-filter") {
            push(&mut f, "glassmorphism", Severity::Info, n, line);
        }
        if l.contains("rounded-2xl") || l.contains("rounded-3xl") {
            rounded += 1;
        }
        if l.contains("transition-all") {
            transition_all += 1;
        }
        if l.contains("font-inter")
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
            if l.contains(b) {
                push(&mut f, "buzzword-copy", Severity::Warn, n, line);
                break;
            }
        }
        if l.contains("lorem ipsum") {
            push(&mut f, "lorem-ipsum", Severity::Fail, n, line);
        }
        if l.contains("trusted by") {
            push(&mut f, "trusted-by-strip", Severity::Info, n, line);
        }
        if l.contains(">submit<") || l.contains(">click here<") || l.contains(">learn more<") {
            push(&mut f, "generic-button-label", Severity::Warn, n, line);
        }
        if l.contains("<img") && !l.contains("alt=") {
            has_alt_missing = true;
            push(&mut f, "img-missing-alt", Severity::Fail, n, line);
        }
        if l.contains("<div") && l.contains("onclick") {
            push(&mut f, "div-onclick", Severity::Fail, n, line);
        }
        if l.contains("outline: none") || l.contains("outline:none") || l.contains("outline-none") {
            push(&mut f, "focus-outline-removed", Severity::Fail, n, line);
        }
        if l.contains(":focus") || l.contains("focus-visible") || l.contains("focus:ring") {
            has_focus = true;
        }
        if l.contains("tabindex=\"")
            && !l.contains("tabindex=\"0\"")
            && !l.contains("tabindex=\"-1\"")
        {
            push(&mut f, "positive-tabindex", Severity::Warn, n, line);
        }
        em_dash += line.matches('—').count();
        if l.contains("100vh") && !l.contains("100dvh") {
            push(&mut f, "vh-not-dvh", Severity::Info, n, line);
        }
        if l.contains("user-scalable=no") || l.contains("maximum-scale=1") {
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
    let is_html = lower.contains("<html") || lower.contains("<div") || lower.contains("<section");
    if is_html && !has_focus {
        push(
            &mut f,
            "no-focus-style",
            Severity::Warn,
            0,
            "no :focus/focus-visible/focus:ring in document",
        );
    }
    if is_html && !lower.contains("viewport") && lower.contains("<html") {
        push(
            &mut f,
            "missing-viewport",
            Severity::Fail,
            0,
            "<html> without viewport meta",
        );
    }
    if lower.contains("pricing") && lower.contains("enterprise") && lower.contains("pro") {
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
        let h = hex.trim().trim_start_matches('#');
        if h.len() != 6 {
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
