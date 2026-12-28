//! NIM-296 C1 row28 adjudication pin (P120 BLOCKED/UNKNOWN —
//! source exists locally, claim settled by test): scope/message
//! shapes serialize without leaking unset fields; version is
//! caller data (V1 vs V3 distinct).
use ref_mem0_client::{ApiVersion, Message, Scope};

#[test]
fn row28_scope_omits_unset_and_version_is_caller_data() {
    let mut scope = Scope::new();
    scope.user_id = Some("u1".into());
    let v = serde_json::to_value(&scope).unwrap();
    assert_eq!(v["user_id"], "u1");
    assert!(
        v.get("agent_id").is_none(),
        "unset scope fields must not serialize"
    );
    assert_ne!(
        format!("{:?}", ApiVersion::V1),
        format!("{:?}", ApiVersion::V3)
    );
    let m = Message::new("user", "hello");
    assert_eq!(m.role, "user");
    assert_eq!(m.content, "hello");
}
