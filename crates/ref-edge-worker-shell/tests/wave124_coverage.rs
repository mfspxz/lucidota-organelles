use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_edge_worker_shell::{
    organelle, GateConfig, MockEnv, SecretGate, Shell, ShellRequest, ShellResponse,
};
use serde_json::{json, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
fn block_on<F: Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, Wake};
    struct W(std::thread::Thread);
    impl Wake for W {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(W(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}
struct NullHost;
impl HostRef for NullHost {
    fn call_organelle(
        &self,
        _c: &str,
        _t: &str,
        _codon: &str,
        _op: &str,
        _i: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("null"))
    }
    fn approve_write_path(&self, _r: &str) -> Result<PathBuf, OrganelleError> {
        Err(OrganelleError::new("denied", "null"))
    }
    fn approve_egress(&self, _u: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::new("denied", "null"))
    }
}
fn call(op: &str, input: Value) -> Result<Value, OrganelleError> {
    organelle().handle(
        &CallContext::new("t", vec!["edge.shell".into()]),
        &NullHost,
        op,
        input,
    )
}
#[test]
fn valid_gate_route_and_match_preserved() {
    let shell = Shell::new()
        .gate(GateConfig {
            header: "x-secret".into(),
            secret_env: "SECRET".into(),
            exempt: vec!["/health".into()],
            query_param: None,
        })
        .route("GET", "/v1/items/:id", |req, _ctx| async move {
            Ok(ShellResponse::ok(json!({"id": req.param("id")})))
        });
    let env: Arc<dyn ref_edge_worker_shell::ShellEnv> =
        Arc::new(MockEnv::new().with_secret("SECRET", "s3cret"));
    let req = ShellRequest::new("GET", "/v1/items/42").with_header("x-secret", "s3cret");
    let resp = block_on(shell.handle(req, env));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body_json()["id"], json!("42"));
    let out = call(
        "match_route",
        json!({"routes":[{"method":"GET","pattern":"/v1/items/:id"}],"method":"GET","path":"/v1/items/42"}),
    )
    .unwrap();
    assert_eq!(out["matched"], json!(true));
}
#[test]
fn defect_organelle_strict_and_schema_closed() {
    for (op, input) in [
        (
            "match_route",
            json!({"routes":[],"method":"GET","path":"/x","admin":true}),
        ),
        (
            "match_route",
            json!({"routes":[{"method":"GET","pattern":"/x","admin":1}],"method":"GET","path":"/x"}),
        ),
        (
            "match_route",
            json!({"routes":[{"method":"GET","pattern":"/x"},{"method":"GET","pattern":"/x"}],"method":"GET","path":"/x"}),
        ),
        ("secret_eq", json!({"a":"x","b":"x","admin":true})),
        ("secret_eq", json!({"a":"x".repeat(9000),"b":"x"})),
        ("ok_envelope", json!({"value":{},"status":"200"})),
        ("ok_envelope", json!({"value":{},"status":99999})),
        ("ok_envelope", json!({"value":{},"status":99})),
        ("ok_envelope", json!({"admin":true})),
        (
            "error_envelope",
            json!({"status":401,"code":"unauthorized","message":42}),
        ),
        ("error_envelope", json!({"status":99999,"code":"x"})),
        ("error_envelope", json!({"status":401,"code":""})),
        ("error_envelope", json!({"status":401,"code":"bad code"})),
    ] {
        assert!(call(op, input.clone()).is_err(), "{op} {input}");
    }
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{} schema open",
            c.op
        );
    }
    let op = format!("bad\u{202e}{}", "x".repeat(300));
    let e = call(&op, json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn defect_pattern_and_method_canonical() {
    for pattern in [
        "/v1/:id/:id",
        "/v1/:id-name",
        "/v1/:9id",
        "/v1//items",
        "/v1/items/",
        "/v1/a:b",
        "/v1/a*b",
        "/v1/*rest/*more",
        "v1/items",
        "/v1/it ems",
    ] {
        assert!(
            call(
                "match_route",
                json!({"routes":[{"method":"GET","pattern":pattern}],"method":"GET","path":"/v1/items"})
            )
            .is_err(),
            "pattern {pattern:?}"
        );
    }
    for method in ["", " GET ", "GE T", "GET\n", "G\u{202e}ET"] {
        assert!(
            call(
                "match_route",
                json!({"routes":[{"method":"GET","pattern":"/x"}],"method":method,"path":"/x"})
            )
            .is_err(),
            "method {method:?}"
        );
    }
    // Path must be a path.
    assert!(call(
        "match_route",
        json!({"routes":[{"method":"GET","pattern":"/x"}],"method":"GET","path":"x"})
    )
    .is_err());
}
#[test]
fn defect_gate_config_validated() {
    let base = GateConfig {
        header: "x-secret".into(),
        secret_env: "SECRET".into(),
        exempt: vec![],
        query_param: None,
    };
    for cfg in [
        GateConfig {
            header: "x-secret\r\nInjected: y".into(),
            ..base.clone()
        },
        GateConfig {
            header: " x-secret ".into(),
            ..base.clone()
        },
        GateConfig {
            header: "bad header".into(),
            ..base.clone()
        },
        GateConfig {
            secret_env: " SECRET ".into(),
            ..base.clone()
        },
        GateConfig {
            secret_env: "SEC\nRET".into(),
            ..base.clone()
        },
        GateConfig {
            exempt: vec!["/*".into()],
            ..base.clone()
        },
        GateConfig {
            exempt: vec!["health".into()],
            ..base.clone()
        },
        GateConfig {
            exempt: vec!["/health".into(), "/health".into()],
            ..base.clone()
        },
        GateConfig {
            exempt: vec!["/hea\u{202e}lth".into()],
            ..base.clone()
        },
        GateConfig {
            query_param: Some("".into()),
            ..base.clone()
        },
        GateConfig {
            query_param: Some(" key ".into()),
            ..base.clone()
        },
    ] {
        assert!(SecretGate::new(cfg.clone()).is_err(), "{cfg:?}");
    }
    assert!(SecretGate::new(base).is_ok());
}
#[test]
fn defect_error_echo_bounded_masked() {
    let shell = Shell::new().route("GET", "/v1/ping", |_req, _ctx| async {
        Ok(ShellResponse::ok(json!({})))
    });
    let env: Arc<dyn ref_edge_worker_shell::ShellEnv> = Arc::new(MockEnv::new());
    let path = format!("/nope\u{202e}\n{}", "x".repeat(500));
    let resp = block_on(shell.handle(ShellRequest::new("GET", path), env.clone()));
    assert_eq!(resp.status, 404);
    let msg = resp.body_json()["message"].as_str().unwrap().to_string();
    assert!(!msg.contains('\u{202e}') && !msg.contains('\n'), "{msg:?}");
    assert!(
        msg.contains('\u{2026}') && msg.chars().count() < 160,
        "{msg:?}"
    );
    let cron = format!("bad\u{202e}\n{}", "x".repeat(500));
    let err = block_on(shell.handle_scheduled(&cron, env)).unwrap_err();
    assert!(
        !err.message.contains('\u{202e}') && !err.message.contains('\n'),
        "{:?}",
        err.message
    );
    assert!(err.message.contains('\u{2026}'), "{:?}", err.message);
}
#[test]
fn defect_body_json_duplicate_keys_and_size_cap() {
    let req = ShellRequest::new("POST", "/x").with_body(br#"{"a":1,"a":2}"#.to_vec());
    assert!(req.body_json().is_err(), "duplicate keys last-wins");
    let req = ShellRequest::new("POST", "/x").with_body(br#"{"a":{"b":1,"b":2}}"#.to_vec());
    assert!(req.body_json().is_err(), "nested duplicate keys last-wins");
    let big = format!("{{\"a\":\"{}\"}}", "x".repeat(5_000_000));
    let req = ShellRequest::new("POST", "/x").with_body(big.into_bytes());
    assert!(req.body_json().is_err(), "unbounded body parsed whole");
    let req = ShellRequest::new("POST", "/x").with_body(br#"{"a":1}"#.to_vec());
    assert_eq!(req.body_json().unwrap(), json!({"a": 1}));
}
