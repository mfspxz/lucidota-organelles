use ref_slop_scan::{contrast_ratio, scan};
fn has(text: &str, rule: &str) -> bool {
    scan(text).findings.iter().any(|f| f.rule == rule)
}
#[test]
fn valid_semantics_preserved78() {
    // Clean document stays low; known slop still fires; contrast exact.
    let clean = "<html><head><meta name=\"viewport\" content=\"width=device-width\"></head><body><main><h1>47 ops teams</h1><img src=\"s.png\" alt=\"Dashboard\"><button>Import the CSV</button><style>a:focus-visible{outline:2px solid #000}</style></main></body></html>";
    assert!(scan(clean).score <= 7);
    assert!(has("<p>Lorem ipsum</p>", "lorem-ipsum"));
    assert!((contrast_ratio("#000000", "#ffffff").unwrap() - 21.0).abs() < 0.01);
    assert_eq!(scan("").score, 0);
}
#[test]
fn substring_false_positives78() {
    // "trusted by" inside "distrusted by" is not a trusted-by strip.
    assert!(!has("<p>distrusted by everyone</p>", "trusted-by-strip"));
    assert!(has("<p>trusted by teams</p>", "trusted-by-strip"));
    // maximum-scale=10 does not disable zoom (prefix match on "=1").
    assert!(!has(
        "<meta name=\"viewport\" content=\"maximum-scale=10\">",
        "zoom-disabled"
    ));
    assert!(has(
        "<meta name=\"viewport\" content=\"maximum-scale=1\">",
        "zoom-disabled"
    ));
    // data-tabindex is not tabindex.
    assert!(!has(
        "<div data-tabindex=\"1\">x</div>",
        "positive-tabindex"
    ));
    assert!(has("<div tabindex=\"1\">x</div>", "positive-tabindex"));
}
#[test]
fn vh_dvh_bypass78() {
    // A 100dvh elsewhere on the line suppressed the 100vh finding.
    assert!(has("height:100vh;width:100dvh", "vh-not-dvh"));
    assert!(has("height: 100vh;", "vh-not-dvh"));
    // 1100vh is not the 100vh unit; pure 100dvh is clean.
    assert!(!has("height:1100vh", "vh-not-dvh"));
    assert!(!has("height:100dvh", "vh-not-dvh"));
}
#[test]
fn pricing_tiers_require_free78() {
    // Evidence claims Free/Pro/Enterprise but "free" was never required.
    assert!(!has(
        "Our pricing: Pro and Enterprise plans",
        "saas-pricing-tiers"
    ));
    assert!(has(
        "Pricing: Free / Pro / Enterprise",
        "saas-pricing-tiers"
    ));
}
#[test]
fn a11y_spacing_and_sign_misses78() {
    // Signed tabindex, spaced outline value, spaced zoom directives.
    assert!(has("<div tabindex=\"+1\">x</div>", "positive-tabindex"));
    assert!(has("a { outline:  none; }", "focus-outline-removed"));
    assert!(has(
        "<meta content=\"user-scalable = no\">",
        "zoom-disabled"
    ));
    assert!(has(
        "<meta content=\"maximum-scale = 1.0\">",
        "zoom-disabled"
    ));
    // Negative/zero tabindex and a real outline stay clean.
    assert!(!has("<div tabindex=\"-1\">x</div>", "positive-tabindex"));
    assert!(!has(
        "a { outline: 2px solid #000; }",
        "focus-outline-removed"
    ));
}
#[test]
fn guard_property78() {
    // Deterministic, score capped at 30, evidence truncated to 120 chars,
    // contrast symmetric.
    let big = "seamlessly\n".repeat(20_000);
    let r = scan(&big);
    assert_eq!(r, scan(&big));
    assert_eq!(r.score, 30);
    assert!(r.findings.iter().all(|f| f.evidence.chars().count() <= 120));
    assert_eq!(
        contrast_ratio("#123456", "#abcdef"),
        contrast_ratio("#abcdef", "#123456")
    );
}
