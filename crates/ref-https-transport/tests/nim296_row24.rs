//! NIM-296 row 24 (C1+C2): SSRF/scheme/header validation. No network.
use ref_https_transport::*;
#[test]
fn c1_r024_public_https_allowed() {
    assert!(validate(&HttpsRequest::get("https://api.example.com/v1")).is_ok());
    assert!(!is_private_host("api.example.com"));
    assert!(!is_private_host("8.8.8.8"));
    assert_eq!(Method::parse("post").unwrap(), Method::Post);
    assert!(Method::parse("BREW").is_err());
}
#[test]
fn c2_r024_private_numeric_forms_and_injection_refused() {
    for url in [
        "https://127.0.0.1/admin",
        "https://2130706433/admin", // 127.0.0.1 as integer
        "https://0x7f000001/admin", // hex
        "https://0177.0.0.1/admin", // octal
        "https://127.1/admin",      // inet_aton short form
        "https://10.0.0.5/",
        "https://169.254.169.254/latest/meta-data/",
        "https://[::1]/",
        "https://localhost/admin",
        "https://foo.localhost/admin",
        "http://api.example.com/", // insecure scheme
        "ftp://api.example.com/",
        "https:///no-host",
    ] {
        assert!(validate(&HttpsRequest::get(url)).is_err(), "{url}");
    }
    // Header CRLF injection refused.
    let req = HttpsRequest::get("https://api.example.com/").header("x-a", "b\r\nInjected: 1");
    assert!(validate(&req).is_err());
    // Explicit opt-in is the only way to private hosts.
    let req = HttpsRequest::get("https://127.0.0.1/").allow_private_hosts(true);
    assert!(validate(&req).is_ok());
    // Truncated response is not silently complete.
    let resp = HttpsResponse {
        status: 200,
        headers: vec![],
        body: vec![1],
        truncated: true,
    };
    assert!(resp.require_complete().is_err());
}
