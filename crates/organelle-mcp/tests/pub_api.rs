//! External consumer of the public library surface (no binary needed).
use organelle_mcp::{frame_reject, handle, parse, serve, MAX_FRAME_BYTES};

#[test]
fn pub_dispatch_and_serve() {
    let req = parse(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap();
    assert!(handle(&req).unwrap().contains(r#""result":{}"#));
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":\"x\",\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\nnot json\n";
    let mut out = Vec::new();
    serve(&input[..], &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.lines().count(), 2, "notification silent: {text}");
    assert!(text.contains("evaluate_preset") && text.contains("-32700"));
    assert!(frame_reject(&"x".repeat(MAX_FRAME_BYTES + 1)).is_some());
}
