use ref_kcore::{handle_op, k_core};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("k_core", &json!({"n":5,"edges":[[0,1],[1,2],[2,0],[0,3]]})).unwrap();
    assert_eq!(v["core"], json!([2, 2, 2, 1, 0]));
    assert_eq!(
        v["hist"],
        json!([{"k":0,"count":1},{"k":1,"count":1},{"k":2,"count":3}])
    );
    assert_eq!(
        handle_op("k_core", &json!({"n":0,"edges":[]})).unwrap()["core"],
        json!([])
    );
    // direct API dedup/self-loop semantics preserved
    assert_eq!(k_core(2, &[(0, 1), (1, 0), (0, 0)]).core, vec![1, 1]);
}
#[test]
fn unknown_fields_rejected() {
    for bad in [
        json!({"n":2,"edges":[[0,1]],"edgez":[[0,1]]}),
        json!({"n":2,"edges":[[0,1]],"N":2}),
        json!({"n":2,"edges":[[0,1]]," n":2}),
        json!({"n":2,"edges":[[0,1]],"config":{"directed":true}}),
        json!({"n":2,"edges":[[0,1]],"directed":null}),
    ] {
        assert!(handle_op("k_core", &bad).is_err(), "{bad}");
    }
}
#[test]
fn typo_field_not_silently_ignored() {
    // caller thinks they set directed/weighted; silently undirected unweighted is wrong
    for bad in [
        json!({"n":2,"edges":[[0,1]],"directed":true}),
        json!({"n":2,"edges":[[0,1]],"weighted":true}),
        json!({"n":2,"edges":[[0,1]],"k":2}),
    ] {
        assert!(handle_op("k_core", &bad).is_err(), "{bad}");
    }
}
#[test]
fn duplicate_edge_rejected_via_handle() {
    assert!(handle_op("k_core", &json!({"n":2,"edges":[[0,1],[0,1]]})).is_err());
    assert!(handle_op("k_core", &json!({"n":3,"edges":[[0,1],[1,2],[0,1]]})).is_err());
}
#[test]
fn reversed_duplicate_edge_rejected_via_handle() {
    assert!(handle_op("k_core", &json!({"n":2,"edges":[[0,1],[1,0]]})).is_err());
}
#[test]
fn self_loop_rejected_via_handle() {
    assert!(handle_op("k_core", &json!({"n":2,"edges":[[0,0],[0,1]]})).is_err());
    assert!(handle_op("k_core", &json!({"n":1,"edges":[[0,0]]})).is_err());
}
