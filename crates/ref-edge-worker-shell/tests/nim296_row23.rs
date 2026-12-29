//! NIM-296 row 23 (C1+C2): secret gate fail-closed, exempt boundaries.
use ref_edge_worker_shell::*;
fn gate(query: bool) -> SecretGate {
    SecretGate::new(GateConfig {
        header: "x-gate-secret".into(),
        secret_env: "GATE_SECRET".into(),
        exempt: vec!["/health".into(), "/public/*".into()],
        query_param: if query { Some("key".into()) } else { None },
    })
    .unwrap()
}
fn env() -> MockEnv {
    MockEnv::new().with_secret("GATE_SECRET", "synthetic-gate-secret")
}
#[test]
fn c1_r023_correct_secret_and_exempt_paths_allowed() {
    let g = gate(false);
    let req =
        ShellRequest::new("GET", "/admin").with_header("X-Gate-Secret", "synthetic-gate-secret");
    assert!(g.allows(&req, &env()));
    assert!(g.allows(&ShellRequest::new("GET", "/health"), &env()));
    assert!(g.allows(&ShellRequest::new("GET", "/public/logo.png"), &env()));
    // Query parsing / body JSON basics.
    let r = ShellRequest::from_target("get", "/v1/items?tag=a%20b&tag=c");
    assert_eq!(r.path, "/v1/items");
    assert_eq!(r.query_first("tag"), Some("a b"));
}
#[test]
fn c2_r023_wrong_missing_secret_and_prefix_tricks_denied() {
    let g = gate(false);
    assert!(!g.allows(&ShellRequest::new("GET", "/admin"), &env()));
    assert!(!g.allows(
        &ShellRequest::new("GET", "/admin").with_header("x-gate-secret", "wrong"),
        &env()
    ));
    assert!(!g.allows(
        &ShellRequest::new("GET", "/admin").with_header("x-gate-secret", ""),
        &env()
    ));
    // No secret configured = deny all non-exempt (fail closed).
    let empty = MockEnv::new();
    assert!(!g.allows(
        &ShellRequest::new("GET", "/admin").with_header("x-gate-secret", "synthetic-gate-secret"),
        &empty
    ));
    // Exempt prefix must be a path boundary, not a string prefix.
    assert!(!g.allows(&ShellRequest::new("GET", "/publicity"), &env()));
    assert!(!g.allows(&ShellRequest::new("GET", "/healthz"), &env()));
    // Query-param secret refused unless explicitly configured.
    let r = ShellRequest::from_target("GET", "/admin?key=synthetic-gate-secret");
    assert!(!g.allows(&r, &env()));
    assert!(gate(true).allows(&r, &env()));
    // Empty body JSON is an error, not silent null.
    assert!(ShellRequest::new("POST", "/x").body_json().is_err());
}
