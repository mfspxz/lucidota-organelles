// Wave122: ref-common (20 tests at wave start).
use ref_common::callkit::{compact_ts, iso_ts};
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
        let _ = s.flush();
        // Keep the socket open briefly: a client that keeps reading
        // past its cap must not be rescued by an early close.
        std::thread::sleep(std::time::Duration::from_millis(900));
    });
    port
}

#[test]
fn valid_semantics_preserved() {
    assert_eq!(iso_ts(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso_ts(-1000), "1969-12-31T23:59:59Z");
    assert_eq!(compact_ts(-1000), "19691231T235959");
    let e = extract_text(
        r#"<html><head><title>Hi &amp; bye</title></head><body><a href="/p?q=1">go</a> text</body></html>"#,
    );
    assert_eq!(e.title.as_deref(), Some("Hi & bye"));
    assert_eq!(e.links, vec!["/p?q=1".to_string()]);
    assert!(e.text.contains("go"), "{}", e.text);
}

#[test]
fn defect_response_header_value_controls_accepted() {
    // Wave88 pinned non-canonical authority refusal (incl. the
    // trailing root dot) — preserved. The response side instead
    // accepted C0/DEL controls in header values and returned
    // them to callers (terminal/log injection via a hostile or
    // compromised server); only the header name was validated.
    let port = serve_once(
        b"HTTP/1.1 200 OK\r\nX-Test: a\x1b[31mred\r\nContent-Length: 2\r\n\r\nok".to_vec(),
    );
    let e = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap_err();
    assert!(
        !e.0.contains('\u{1b}'),
        "control echoed in error: {:?}",
        e.0
    );
    // HTAB in a value stays valid.
    let port =
        serve_once(b"HTTP/1.1 200 OK\r\nX-Test: a\tb\r\nContent-Length: 2\r\n\r\nok".to_vec());
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.status, 200);
}

#[test]
fn defect_unquoted_href_truncated_at_slash() {
    // Unquoted attribute values end at whitespace or '>', not at
    // '/': href=/a/b is one value. The parser cut it at the first
    // slash, yielding an empty link.
    let e = extract_text(r#"<a href=/a/b>c</a> <a href=page.html>d</a> <a href=/x/>e</a>"#);
    assert_eq!(
        e.links,
        vec![
            "/a/b".to_string(),
            "page.html".to_string(),
            "/x/".to_string()
        ]
    );
}

#[test]
fn defect_mismatched_close_ends_script_skip() {
    // A stray </style> inside <script> decremented the shared skip
    // depth, leaking the rest of the script into visible text (and
    // vice versa). Skip state must track which element opened it.
    let e = extract_text(
        "<script>var a='</style>'; SECRET1</script><style>.x{content:'</script>'} SECRET2</style>visible",
    );
    assert!(!e.text.contains("SECRET1"), "script leaked: {}", e.text);
    assert!(!e.text.contains("SECRET2"), "style leaked: {}", e.text);
    assert!(e.text.contains("visible"), "{}", e.text);
}

#[test]
fn defect_invisible_chars_leak_via_entities_and_echoes() {
    // Numeric entities decoded bidi overrides / C1 controls into
    // extracted text (Trojan-source class); only C0/DEL were
    // filtered. The same invisible set must be masked in error
    // echoes of malformed response heads.
    let e = extract_text("<p>a&#x202e;b&#x2066;c&#x85;d&#x9b;e&#xfeff;f</p>");
    for bad in ['\u{202e}', '\u{2066}', '\u{85}', '\u{9b}', '\u{feff}'] {
        assert!(
            !e.text.contains(bad),
            "entity U+{:04X} decoded into text: {:?}",
            bad as u32,
            e.text
        );
    }
    let port = serve_once(
        "HTTP/1.1 200 OK\r\nBad\u{202e}HeaderLineWithoutColon\r\n\r\n"
            .as_bytes()
            .to_vec(),
    );
    let err = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap_err();
    assert!(
        !err.0.contains('\u{202e}'),
        "bidi echo in error: {:?}",
        err.0
    );
}

#[test]
fn defect_chunked_body_read_past_cap() {
    // A chunk declaring far more than max_bytes was read to its
    // end (discarding past the cap) before truncation was
    // reported: a trickling server holds the client for the whole
    // declared chunk. The cap must stop the read.
    let mut resp =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
    resp.extend_from_slice(b"fffffff\r\n0123456789abcdef");
    let port = serve_once(resp);
    let start = std::time::Instant::now();
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 4).unwrap();
    assert!(r.truncated);
    assert_eq!(r.body, b"0123");
    assert!(
        start.elapsed() < std::time::Duration::from_millis(600),
        "read past cap took {:?}",
        start.elapsed()
    );
}
