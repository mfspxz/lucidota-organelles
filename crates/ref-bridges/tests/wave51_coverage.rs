use ref_bridges::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("holdout", &json!({"n":3,"edges":[[0,1,255],[1,2,0]]})).unwrap();
    assert_eq!(
        r["n_train"].as_u64().unwrap() + r["n_held"].as_u64().unwrap(),
        2
    );
    let r = handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,0],[0,1]],"node_types":[1,0],
        "node_ids":["a","b"],"type_names":["t0","t1"]}),
    )
    .unwrap();
    assert_eq!(r["n_pairs"], 1);
    assert!(handle_op("holdout", &json!({"n":2,"edges":[[0,1]],"seed":0})).is_ok());
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(
        handle_op("bridges", &json!({"n":2,"edges":[[0,1]],"seed":1})).is_err(),
        "seed irrelevant to bridges"
    );
    assert!(handle_op("bridges", &json!({"n":2,"edges":[[0,1]],"bogus":1})).is_err());
    assert!(handle_op("holdout", &json!({"n":2,"edges":[[0,1]],"seeds":1})).is_err());
    assert!(handle_op("bridges", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn mistyped_pred_and_seed_not_defaulted() {
    for e in [
        json!([0, 1, "1"]),
        json!([0, 1, 256]),
        json!([0, 1, 300]),
        json!([0, 1, -1]),
        json!([0, 1, 1.5]),
    ] {
        assert!(
            handle_op("bridges", &json!({"n":2,"edges":[e]})).is_err(),
            "{e}"
        );
    }
    for seed in [json!("42"), json!(-1), json!(1.5), json!(null)] {
        assert!(
            handle_op("holdout", &json!({"n":2,"edges":[[0,1]],"seed":seed})).is_err(),
            "{seed}"
        );
    }
}
#[test]
fn node_metadata_strict() {
    for patch in [
        json!({"node_types":[0]}),
        json!({"node_types":[0,0,0]}),
        json!({"node_types":[0,"x"]}),
        json!({"node_types":[0,256]}),
        json!({"node_types":"x"}),
        json!({"node_ids":["a"]}),
        json!({"node_ids":["a","a"]}),
        json!({"node_ids":["a"," a"]}),
        json!({"node_ids":["a",""]}),
        json!({"node_ids":["a",1]}),
        json!({"node_ids":"x"}),
        json!({"type_names":[1]}),
        json!({"type_names":[""]}),
        json!({"type_names":[" t"]}),
        json!({"type_names":"x"}),
    ] {
        let mut v = json!({"n":2,"edges":[[0,1]]});
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(handle_op("bridges", &v).is_err(), "{patch}");
    }
}
#[test]
fn unbounded_edges_capped() {
    let edges: Vec<_> = (0..1_000_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op("bridges", &json!({"n":2,"edges":edges})).is_err());
}
#[test]
fn inconsistent_type_metadata_rejected() {
    // type_id beyond type_names silently named "?" downstream.
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],"node_types":[5,0],"type_names":["only"]})
    )
    .is_err());
    assert!(handle_op("bridges", &json!({"n":2,"edges":[[0,1]],"type_names":[]})).is_err());
}
