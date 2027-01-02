//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_common::callkit::{compact_ts, iso_ts};
use ref_common::{extract_text, http_get, http_post_json};
use std::io::{Read, Write};

fn serve_once(response: Vec<u8>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let n = s.read(&mut buf).unwrap_or(0);
        let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
        let _ = s.write_all(&response);
    });
    (port, rx)
}
fn resp(head: &str, body: &[u8]) -> Vec<u8> {
    let mut v = head.as_bytes().to_vec();
    v.extend_from_slice(body);
    v
}

#[test]
fn valid_semantics_preserved_wave157() {
    let e = extract_text(
        "<html><head><title>Hi &amp; bye</title></head><body><a href=\"/p\">world</a></body></html>",
    );
    assert_eq!(e.title.as_deref(), Some("Hi & bye"));
    assert_eq!(e.links, vec!["/p".to_string()]);
    assert_eq!(iso_ts(1_795_405_565_000), "2026-11-23T03:46:05Z");
    assert_eq!(compact_ts(0), "19700101T000000");
    let (port, _rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n",
        b"ok",
    ));
    let r = http_get(&format!("http://127.0.0.1:{port}/x?q=1"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"ok");
    assert!(!r.truncated);
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    // Extended invisibles decoded from numeric entities into text.
    let e = extract_text("<p>a&#xE0100;b&#x3164;c&#x2800;d</p>");
    assert!(
        !e.text.contains('\u{e0100}')
            && !e.text.contains('\u{3164}')
            && !e.text.contains('\u{2800}'),
        "leaked {:?}",
        e.text
    );
    // Malformed-header error echo carried them raw, truncation "...".
    let bad_name = format!("X{}\u{e0100}", "y".repeat(100));
    let (port, _rx) = serve_once(resp(
        &format!("HTTP/1.1 200 OK\r\n{bad_name}: v\r\nContent-Length: 0\r\n\r\n"),
        b"",
    ));
    let err = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap_err();
    assert!(!err.0.contains('\u{e0100}'), "leaked {:?}", err.0);
    assert!(err.0.contains('\u{2026}'), "no marker {}", err.0);
}

#[test]
fn defect_url_query_trailing_dot_scheme_case() {
    // Query with no path: authority swallowed "?q=1" and the host
    // check refused a canonical URL.
    let (port, rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n",
        b"ok",
    ));
    let r = http_get(&format!("http://127.0.0.1:{port}?q=1"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"ok");
    let req = rx.recv().unwrap();
    assert!(req.starts_with("GET /?q=1 "), "{req}");
    // Trailing root dot stays refused (wave88 pinned non-canonical
    // authority in this strict reference client; not reversed).
    let err = http_get("http://127.0.0.1./", 500, 64).unwrap_err();
    assert!(err.0.contains("bad host"), "{err}");
    // Scheme is case-insensitive (RFC 9110); HTTP:// was refused.
    let (port, _rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n",
        b"ok",
    ));
    let r = http_get(&format!("HTTP://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"ok");
}

#[test]
fn defect_post_json_truncated_ignored() {
    // Core defect: a truncated body that still parsed (complete JSON
    // plus padding inside the cap) was returned as a whole response.
    let body = format!("{{\"a\":1}}{}", " ".repeat(200));
    let (port, _rx) = serve_once(resp(
        &format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ),
        body.as_bytes(),
    ));
    let err = http_post_json(
        &format!("http://127.0.0.1:{port}/chat"),
        &serde_json::json!({"m":1}),
        3000,
        32,
    )
    .unwrap_err();
    assert!(err.0.contains("truncated"), "{err}");
    // http_get still returns the flagged partial body as data.
    let (port, _rx) = serve_once(resp(
        &format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ),
        body.as_bytes(),
    ));
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 32).unwrap();
    assert!(r.truncated && r.body.len() == 32);
}

#[test]
fn defect_template_content_and_named_entities() {
    // <template> content is inert, not rendered text/links.
    let e = extract_text(
        "<body><p>shown</p><template><p>hidden</p><a href=\"/t\">t</a></template></body>",
    );
    assert!(e.text.contains("shown"), "{}", e.text);
    assert!(!e.text.contains("hidden"), "template leaked: {}", e.text);
    assert!(e.links.is_empty(), "{:?}", e.links);
    // HTML named entities beyond the small table.
    let e = extract_text("<p>a&Tab;b&NewLine;c &AMP; d &LT;x&GT;</p>");
    assert_eq!(e.text, "a b c & d <x>", "{}", e.text);
}

#[test]
fn defect_chunked_trailer_controls_accepted() {
    // Trailer lines were swallowed unvalidated: control bytes and
    // malformed lines after the terminal chunk passed silently.
    let (port, _rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nok\r\n0\r\nX-Bad: a\u{1b}[31mred\r\n\r\n",
        b"",
    ));
    let err = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap_err();
    assert!(err.0.contains("trailer"), "{err}");
    let (port, _rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nok\r\n0\r\nnot-a-header\r\n\r\n",
        b"",
    ));
    let err = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap_err();
    assert!(err.0.contains("trailer"), "{err}");
    // Well-formed trailers still pass.
    let (port, _rx) = serve_once(resp(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nok\r\n0\r\nX-Trailer: fine\r\n\r\n",
        b"",
    ));
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"ok");
}
