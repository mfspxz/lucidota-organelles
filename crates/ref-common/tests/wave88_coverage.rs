// Wave88: ref-common (14 tests at wave start).
use ref_common::callkit::{civil_from_unix, iso_ts};
use ref_common::{extract_text, http_get};
use std::io::{Read, Write};

fn serve_once(response: Vec<u8>) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let _ = s.write_all(&response);
    });
    port
}

#[test]
fn valid_semantics_preserved() {
    let port = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello".to_vec());
    let r = http_get(&format!("http://127.0.0.1:{port}/x"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"hello");
    let e = extract_text("<title>T</title><p>Hello <a href=\"/p\">world</a></p>");
    assert_eq!(e.title.as_deref(), Some("T"));
    assert_eq!(e.links, vec!["/p".to_string()]);
    assert_eq!(iso_ts(0), "1970-01-01T00:00:00Z");
}

#[test]
fn defect_entity_decode_panic_and_nul() {
    // '&' + multibyte chars: the 12-byte entity window split a char
    // boundary and panicked.
    let e = extract_text("<p>&éééééé; tail</p>");
    assert!(e.text.contains("tail"), "{}", e.text);
    // NUL numeric entity must not inject a NUL into extracted text.
    let e = extract_text("<p>a&#0;b</p>");
    assert!(!e.text.contains('\0'), "NUL injected: {:?}", e.text);
}

#[test]
fn defect_script_style_content_leaks_links_and_title() {
    let e = extract_text(
        "<script><a href=\"/evil\">x</a><title>Fake</title></script>\
         <style><a href=\"/css\">y</a></style>\
         <title>Real</title><p>body <a href=\"/ok\">ok</a></p>",
    );
    assert_eq!(e.links, vec!["/ok".to_string()], "links {:?}", e.links);
    assert_eq!(e.title.as_deref(), Some("Real"));
}

#[test]
fn defect_url_noncanonical_authority() {
    // Assert the parse refusal itself, not a downstream DNS/connect
    // failure (which masked acceptance in the first fixture).
    for (url, needle) in [
        ("http://127.0.0.1:08080/", "port"), // leading-zero port
        ("http://0177.0.0.1/", "host"),      // leading-zero IPv4 octet
        ("http://example..com/", "host"),    // empty host label
        ("http://.example.com/", "host"),    // leading empty label
        ("http://example.com./", "host"),    // trailing empty label
        ("http://exa_mple.com/", "host"),    // underscore host label
    ] {
        let e = http_get(url, 500, 64).unwrap_err();
        assert!(
            e.0.contains(needle) && e.0.contains("bad"),
            "{url} not refused at parse: {}",
            e.0
        );
    }
}

#[test]
fn defect_error_echo_and_header_count_unbounded() {
    // Malformed status line echoed whole (head cap is 64KiB).
    let mut resp = b"HTTP/9.9 ".to_vec();
    resp.extend(vec![b'x'; 5000]);
    resp.extend(b"\r\n\r\n");
    let port = serve_once(resp);
    let e = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 64).unwrap_err();
    assert!(e.0.len() < 300, "status echo {} chars", e.0.len());
    // Thousands of headers accepted into an unbounded Vec.
    let mut resp = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n".to_vec();
    for i in 0..2000 {
        resp.extend(format!("X-H-{i}: v\r\n").as_bytes());
    }
    resp.extend(b"\r\n");
    let port = serve_once(resp);
    assert!(
        http_get(&format!("http://127.0.0.1:{port}/"), 3000, 64).is_err(),
        "2000 headers accepted"
    );
}

#[test]
fn defect_interim_1xx_response_treated_as_final() {
    // A 100 Continue head followed by the real response: the interim
    // head was returned as the final response with framing garbage body.
    let port = serve_once(
        b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello".to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"hello");
    // Civil conversion extremes are exact (guard folded in).
    let (y, ..) = civil_from_unix(i64::MAX);
    assert!(y > 9999, "y={y}");
    assert_eq!(civil_from_unix(-1), (1969, 12, 31, 23, 59, 59));
    assert_eq!(iso_ts(-1000), "1969-12-31T23:59:59Z");
}
