//! NIM-296 row 36 (C1+C2): OFFLINE routing/secret hygiene only.
//! No NIM fired, no network. Live-model behaviour remains UNKNOWN.
use ref_model_call_live::*;
fn config() -> RouterConfig {
    RouterConfig {
        lanes: vec![Lane {
            name: "nvidia".into(),
            base_url: "https://example.test/v1".into(),
            credential: None,
            models: vec!["qwen/qwen4-35b-a3b".into(), "other".into()],
            strategy: ModelStrategy::PoolOrder,
            timeout_ms: 30_000,
            model_timeouts_ms: vec![("other".into(), 5_000)],
            max_response_bytes: 1_048_576,
            allow_http: false,
            abort_lane_on_429: true,
            headers: vec![],
        }],
        aliases: vec![("nim".into(), "nvidia".into())],
        failover: FailoverPolicy {
            failover_statuses: vec![429],
            failover_on_5xx: true,
            failover_on_transport_error: true,
            max_attempts: Some(3),
        },
    }
}
#[test]
fn c1_r036_pin_parsing_alias_and_timeout_override() {
    let c = config();
    let pin = parse_pin("nim/qwen/qwen4-35b-a3b", &c).unwrap();
    assert_eq!(pin.lane, "nvidia");
    assert_eq!(pin.model, "qwen/qwen4-35b-a3b");
    assert_eq!(c.lane("nvidia").unwrap().timeout_for("other"), 5_000);
    assert_eq!(
        c.lane("nvidia").unwrap().timeout_for("qwen/qwen4-35b-a3b"),
        30_000
    );
    let req = ChatRequest::new(vec![ChatMessage::text("user", "hi")]).max_tokens(16);
    assert_eq!(req.messages.len(), 1);
}
#[test]
fn c2_r036_bad_pins_and_secret_debug_redacted() {
    let c = config();
    assert!(parse_pin("unknown/model", &c).is_none());
    assert!(parse_pin("/model", &c).is_none());
    assert!(parse_pin("nim/", &c).is_none());
    assert!(parse_pin("no-slash", &c).is_none());
    let s = SecretString::new("SYNTHETIC-SECRET");
    assert!(!format!("{s:?}").contains("SYNTHETIC-SECRET"));
}
