//! NIM-296 C1 row25 adjudication pin (P159): thing_id is stable
//! across key order (sha256 canonical, never process hash) and
//! floats are refused (negative control).
use ref_graph_store::thing_id;

#[test]
fn row25_thing_id_stable_and_float_refused() {
    let a = serde_json::json!({"kind": "node", "name": "x"});
    let b = serde_json::json!({"name": "x", "kind": "node"});
    assert_eq!(thing_id(&a).unwrap(), thing_id(&b).unwrap());
    let c = serde_json::json!({"kind": "node", "name": "y"});
    assert_ne!(thing_id(&a).unwrap(), thing_id(&c).unwrap());
    assert!(thing_id(&serde_json::json!({"v": 1.5})).is_err());
}
