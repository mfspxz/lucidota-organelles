//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_slop_scan::{contrast_ratio, scan};
fn has(text: &str, rule: &str) -> bool {
    scan(text).findings.iter().any(|f| f.rule == rule)
}
fn run_bin(args: &[&str]) -> (bool, String, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ref-slop-scan"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
#[test]
fn valid_semantics_preserved_wave142() {
    assert!(has("<p>Lorem ipsum</p>", "lorem-ipsum"));
    assert!(has("height:100vh", "vh-not-dvh"));
    assert!(has("<div onclick=\"x()\">y</div>", "div-onclick"));
    assert!(!has("<img src=\"a.png\" alt=\"A\">", "img-missing-alt"));
    assert!((contrast_ratio("#000000", "#ffffff").unwrap() - 21.0).abs() < 0.01);
    assert_eq!(scan("").score, 0);
}
#[test]
fn unicode_and_word_boundaries() {
    // Phrase/token matches fired inside longer unicode words.
    assert!(!has("<p>lorem ipsumx</p>", "lorem-ipsum"));
    assert!(!has("<p>distrusted byx</p>", "trusted-by-strip"));
    assert!(!has(
        "pricing enterprise pro free\u{e9}",
        "saas-pricing-tiers"
    ));
    assert!(has("pricing enterprise pro free", "saas-pricing-tiers"));
    // Identifier-embedded 100vh is not the CSS unit.
    assert!(!has("my100vh", "vh-not-dvh"));
    assert!(has("height:100vh;", "vh-not-dvh"));
}
#[test]
fn outline_zero_and_boolean_attrs() {
    assert!(has("a { outline: 0; }", "focus-outline-removed"));
    assert!(has("a { outline:0px; }", "focus-outline-removed"));
    assert!(!has(
        "a { outline: 0.5px solid #000; }",
        "focus-outline-removed"
    ));
    // Boolean alt attribute counts; alt-like text does not.
    assert!(!has("<img src=\"a.png\" alt>", "img-missing-alt"));
    assert!(!has(
        "<img src=\"a.png\" alt src=\"b.png\">",
        "img-missing-alt"
    ));
    assert!(has("<img src=\"a.png\" data-alt=\"x\">", "img-missing-alt"));
}
#[test]
fn tabindex_and_zoom_value_parsing() {
    assert!(!has("<div _tabindex=\"1\">x</div>", "positive-tabindex"));
    assert!(!has("<div tabindex=\"1.5\">x</div>", "positive-tabindex"));
    assert!(has("<div tabindex=\"2\">x</div>", "positive-tabindex"));
    assert!(has("<meta content=\"user-scalable=0\">", "zoom-disabled"));
    assert!(!has("<meta content=\"user-scalable=1\">", "zoom-disabled"));
    assert!(has("<meta content=\"maximum-scale=.5\">", "zoom-disabled"));
}
#[test]
fn token_boundaries_for_class_rules() {
    let r = scan("<div class=\"rounded-2xlx rounded-2xlx rounded-3xlx rounded-2xlx\"></div>");
    assert!(
        !r.findings.iter().any(|f| f.rule == "rounded-everywhere"),
        "{:?}",
        r.findings
    );
    let r = scan("<div class=\"rounded-2xl rounded-2xl rounded-3xl rounded-2xl\"></div>");
    assert!(r.findings.iter().any(|f| f.rule == "rounded-everywhere"));
    assert!(!has(
        "<div class=\"xbackdrop-blurx\"></div>",
        "glassmorphism"
    ));
    assert!(has("<div class=\"backdrop-blur\"></div>", "glassmorphism"));
    assert!(!has("<p class=\"font-interx\">y</p>", "default-font-inter"));
}
#[test]
fn cli_duplicate_and_range_threshold() {
    let dir = std::env::temp_dir().join(format!("w142slop{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("a.txt");
    std::fs::write(&p, "clean text").unwrap();
    let ps = p.to_string_lossy().into_owned();
    // Duplicate --threshold silently last-won; out-of-range never/always fails.
    let (ok, _o, err) = run_bin(&["--threshold", "5", "--threshold", "6", &ps]);
    assert!(!ok && err.contains("threshold"), "{err}");
    let (ok, _o, err) = run_bin(&["--threshold", "31", &ps]);
    assert!(!ok && err.contains("threshold"), "{err}");
    let (ok, _o, err) = run_bin(&["--threshold", "0", &ps]);
    assert!(!ok && err.contains("threshold"), "{err}");
    let (ok, _o, _e) = run_bin(&["--threshold", "16", &ps]);
    assert!(ok);
    let _ = std::fs::remove_dir_all(&dir);
}
