use ref_slop_scan::{contrast_ratio, scan};
#[test]
fn contrast_no_panic_and_strict_hex() {
    // 6-byte non-ASCII: byte slicing used to panic on char boundary.
    assert_eq!(contrast_ratio("aéaaa", "#ffffff"), None);
    assert_eq!(contrast_ratio("##000000", "#ffffff"), None, "double hash");
    assert_eq!(contrast_ratio("#00000g", "#ffffff"), None);
    assert!((contrast_ratio("#000000", "#ffffff").unwrap() - 21.0).abs() < 0.01);
    assert_eq!(
        contrast_ratio("#fff", "#000"),
        None,
        "3-digit preserved as None"
    );
}
#[test]
fn json_escapes_control_chars_losslessly() {
    let r = scan("<p>\"seamlessly\"\ttab\rcr\u{1}ctl\\back</p>");
    let j = r.to_json();
    assert!(j.contains("\\t"), "tab escaped: {j}");
    assert!(j.contains("\\r"), "CR escaped: {j}");
    assert!(j.contains("\\u0001"), "control escaped: {j}");
    assert!(
        !j.chars().any(|c| (c as u32) < 0x20),
        "no raw control in JSON"
    );
}
#[test]
fn pricing_tiers_word_boundaries() {
    let r = scan("Our pricing for enterprise product teams");
    assert!(
        !r.findings.iter().any(|f| f.rule == "saas-pricing-tiers"),
        "'pro' inside 'product' is not a tier: {:?}",
        r.findings
    );
    let r = scan("Pricing: Free / Pro / Enterprise");
    assert!(r.findings.iter().any(|f| f.rule == "saas-pricing-tiers"));
}
#[test]
fn rounded_transition_count_occurrences_not_lines() {
    let r = scan("<div class=\"rounded-2xl rounded-2xl rounded-3xl rounded-2xl\"></div>");
    assert!(
        r.findings.iter().any(|f| f.rule == "rounded-everywhere"),
        "{:?}",
        r.findings
    );
    let r = scan("<div class=\"transition-all transition-all transition-all\"></div>");
    assert!(
        r.findings
            .iter()
            .any(|f| f.rule == "transition-all-everywhere"),
        "{:?}",
        r.findings
    );
}
#[test]
fn img_alt_attribute_detection() {
    let r = scan("<img src=\"a.png\" data-alt=\"x\">");
    assert!(
        r.findings.iter().any(|f| f.rule == "img-missing-alt"),
        "data-alt is not alt"
    );
    let r = scan("<img src=\"a.png\" alt = \"Dashboard\">");
    assert!(
        !r.findings.iter().any(|f| f.rule == "img-missing-alt"),
        "spaced alt= counts"
    );
    let r = scan("<image src=\"a.png\"></image>");
    assert!(
        !r.findings.iter().any(|f| f.rule == "img-missing-alt"),
        "<image> is not <img>"
    );
}
#[test]
fn a11y_misses_and_findings_capped() {
    let r = scan("<div tabindex='1'>x</div>");
    assert!(
        r.findings.iter().any(|f| f.rule == "positive-tabindex"),
        "single-quoted tabindex"
    );
    let r = scan("<button> Submit </button>");
    assert!(
        r.findings.iter().any(|f| f.rule == "generic-button-label"),
        "spaced button label"
    );
    let r = scan("<div tabindex=\"0\">x</div>");
    assert!(!r.findings.iter().any(|f| f.rule == "positive-tabindex"));
    let big = "seamlessly\n".repeat(20_000);
    let r = scan(&big);
    assert!(
        r.findings.len() <= 10_000,
        "findings capped, got {}",
        r.findings.len()
    );
    assert_eq!(r.score, 30);
}
