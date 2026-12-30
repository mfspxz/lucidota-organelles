// Wave56: ref-common (8 tests / 693 LOC at wave start).
use ref_common::callkit::{civil_from_unix, compact_ts, iso_ts};
use ref_common::{extract_text, http_get};
use std::io::{Read, Write};

fn serve_once(response: Vec<u8>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
            let _ = s.write_all(&response);
        }
    });
    (port, rx)
}

#[test]
fn valid_semantics_preserved() {
    assert_eq!(civil_from_unix(0), (1970, 1, 1, 0, 0, 0));
    assert_eq!(civil_from_unix(-1), (1969, 12, 31, 23, 59, 59));
    assert_eq!(iso_ts(1_795_405_565_000), "2026-11-23T03:46:05Z");
    assert_eq!(compact_ts(1_795_405_565_000), "20261123T034605");
    let e = extract_text("<title>Hi</title><p>Hello <a href=\"/p\">world</a></p>");
    assert_eq!(e.title.as_deref(), Some("Hi"));
    assert!(e.text.contains("Hello") && e.text.contains("world"));
    assert_eq!(e.links, vec!["/p".to_string()]);
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/x?q=1"), 3000, 1024).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"hello");
    assert!(!r.truncated);
}

#[test]
fn url_injection_and_noncanonical_authority_rejected() {
    // CRLF / space in path must not be written raw into the request line.
    let (port, _rx) =
        serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec());
    assert!(http_get(
        &format!("http://127.0.0.1:{port}/x\r\nInjected: y"),
        1000,
        1024
    )
    .is_err());
    assert!(http_get(&format!("http://127.0.0.1:{port}/x y"), 1000, 1024).is_err());
    // userinfo, empty host, port 0, padded host are not canonical authorities.
    assert!(http_get(&format!("http://user@127.0.0.1:{port}/"), 1000, 1024).is_err());
    assert!(http_get(&format!("http://:{port}/"), 1000, 1024).is_err());
    assert!(http_get("http://127.0.0.1:0/", 1000, 1024).is_err());
    assert!(http_get(&format!("http:// 127.0.0.1:{port}/"), 1000, 1024).is_err());
    // Fragment is client-side only: never sent to the server.
    let (port2, rx) =
        serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec());
    let r = http_get(&format!("http://127.0.0.1:{port2}/x#secret"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"ok");
    let req = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
    assert!(!req.contains("secret"), "fragment leaked: {req}");
    assert!(req.starts_with("GET /x HTTP/1.1"), "{req}");
}

#[test]
fn response_framing_exact() {
    // Body must stop at Content-Length even if more bytes arrive in one read.
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhelloEXTRA".to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"hello");
    assert!(!r.truncated);
    // Short body vs declared Content-Length is truncation, not success.
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nhi".to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"hi");
    assert!(r.truncated, "incomplete body not flagged");
    // Chunked transfer-encoding is decoded, not returned as framing garbage.
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n0\r\n\r\n"
            .to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).unwrap();
    assert_eq!(r.body, b"hello");
    assert!(!r.truncated);
    // Conflicting / invalid Content-Length is refused, not last-wins/ignored.
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 9\r\nConnection: close\r\n\r\nhello"
            .to_vec(),
    );
    assert!(http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).is_err());
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: nope\r\nConnection: close\r\n\r\nhello".to_vec(),
    );
    assert!(http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).is_err());
}

#[test]
fn max_bytes_overflow_and_bad_status_line() {
    // max_bytes = usize::MAX must not overflow (max_bytes + 1).
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_vec(),
    );
    let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, usize::MAX).unwrap();
    assert_eq!(r.body, b"hello");
    assert!(!r.truncated);
    // Non-HTTP protocol token / out-of-range status are not a response.
    let (port, _rx) =
        serve_once(b"XYZ 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec());
    assert!(http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).is_err());
    let (port, _rx) = serve_once(
        b"HTTP/1.1 999 Weird\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec(),
    );
    assert!(http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).is_err());
    // Header line without a colon is malformed, not silently dropped.
    let (port, _rx) = serve_once(
        b"HTTP/1.1 200 OK\r\ngarbage-header-line\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            .to_vec(),
    );
    assert!(http_get(&format!("http://127.0.0.1:{port}/"), 3000, 1024).is_err());
}

#[test]
fn extract_unicode_and_href_case_preserved() {
    let e = extract_text("<p>héllo <a HREF=\"/Path/Üser\">wörld</a> — café</p>");
    assert!(e.text.contains("héllo"), "mojibake: {}", e.text);
    assert!(e.text.contains("wörld"), "mojibake: {}", e.text);
    assert!(e.text.contains("café"), "mojibake: {}", e.text);
    assert_eq!(e.links, vec!["/Path/Üser".to_string()]);
    let e = extract_text("<title>caf&eacute; &amp; bar</title><p>fish &amp; chips</p>");
    assert!(e.text.contains("fish & chips"), "entities: {}", e.text);
}

#[test]
fn extract_false_attrs_selfclosing_and_comments() {
    // data-href is not href; href= inside another attribute value is not a link.
    let e = extract_text("<a data-href=\"/nope\" title=\"href=/alsono\" href=\"/yes\">x</a>");
    assert_eq!(e.links, vec!["/yes".to_string()]);
    // Self-closing script/style must not swallow the rest of the document.
    let e = extract_text("<script/>after-script <style/>after-style");
    assert!(e.text.contains("after-script"), "swallowed: {}", e.text);
    assert!(e.text.contains("after-style"), "swallowed: {}", e.text);
    // Comment content (even containing '>') is not visible text.
    let e = extract_text("<!-- a > secret -->visible");
    assert!(e.text.contains("visible"), "{}", e.text);
    assert!(!e.text.contains("secret"), "comment leaked: {}", e.text);
    // Script/style bodies still excluded.
    let e = extract_text("<script>var secret=1;</script>shown<style>.x{}</style>");
    assert!(
        e.text.contains("shown") && !e.text.contains("secret"),
        "{}",
        e.text
    );
}
