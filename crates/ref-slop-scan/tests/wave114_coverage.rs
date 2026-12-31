use ref_slop_scan::scan;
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
fn valid_semantics_preserved_wave114() {
    assert!(has("<p>Lorem ipsum</p>", "lorem-ipsum"));
    assert!(has("<div onclick=\"x()\">y</div>", "div-onclick"));
    assert!(has("<img src=\"a.png\">", "img-missing-alt"));
    assert!(!has("<img src=\"a.png\" alt=\"A\">", "img-missing-alt"));
    assert_eq!(scan("").score, 0);
}
#[test]
fn cli_strict_and_json_escape_wave114() {
    // Unknown flags were treated as paths; a mistyped/missing
    // --threshold silently defaulted to 16; the JSON file name was
    // "escaped" by replacing quotes, corrupting backslashes.
    let dir = std::env::temp_dir().join(format!("slop114-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("a\\b\"c.html");
    std::fs::write(&p, "<p>hi</p>").unwrap();
    let ps = p.to_string_lossy().into_owned();
    assert!(
        !run_bin(&["--bogus", &ps]).0,
        "unknown flag accepted as path"
    );
    assert!(
        !run_bin(&["--threshold"]).0,
        "missing threshold value defaulted"
    );
    assert!(
        !run_bin(&["--threshold", "abc", &ps]).0,
        "mistyped threshold defaulted"
    );
    assert!(
        !run_bin(&["--threshold", &ps]).0,
        "path consumed as threshold"
    );
    let (ok, out, err) = run_bin(&["--json", &ps]);
    assert!(ok, "{err}");
    assert!(
        out.contains("a\\\\b\\\"c.html"),
        "file name not JSON-escaped: {out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn div_onclick_boundaries_wave114() {
    assert!(!has("<divx onclick=\"x()\">y</divx>", "div-onclick"));
    assert!(!has("<div data-onclick=\"x()\">y</div>", "div-onclick"));
    assert!(!has("<div>onclick=\"x()\" is text</div>", "div-onclick"));
    assert!(has(
        "<div class=\"c\" onclick = \"x()\">y</div>",
        "div-onclick"
    ));
}
#[test]
fn img_alt_quoted_wave114() {
    // alt= inside a quoted attribute value is not an alt attribute;
    // a > inside quotes does not end the tag before a real alt.
    assert!(has(
        "<img title=\"x alt = y\" src=\"a.png\">",
        "img-missing-alt"
    ));
    assert!(!has(
        "<img title=\"a>b\" alt=\"A\" src=\"a.png\">",
        "img-missing-alt"
    ));
}
#[test]
fn buzzword_boundaries_wave114() {
    assert!(!has("<p>unseamlessly done</p>", "buzzword-copy"));
    assert!(has("<p>seamlessly done</p>", "buzzword-copy"));
    assert!(!has("<p>delve intox</p>", "buzzword-copy"));
    assert!(has("<p>delve into this</p>", "buzzword-copy"));
}
#[test]
fn html_tag_boundaries_wave114() {
    // <htmlx>/<divx> are not html/div: no missing-viewport/no-focus.
    assert!(!has("<htmlx><body>hi</body></htmlx>", "missing-viewport"));
    assert!(!has("<divx>hi</divx>", "no-focus-style"));
    assert!(has("<html><body>hi</body></html>", "missing-viewport"));
}
