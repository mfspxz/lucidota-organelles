//! NIM-296 row 35 (C1+C2): commit id binding to key/value/parent.
use ref_typed_commit::{commit_id_for, value_hash_for};
#[test]
fn c1_r035_commit_id_deterministic_and_chained() {
    let vh = value_hash_for(&serde_json::json!({"n":1})).unwrap();
    let id = commit_id_for("k", &vh, "genesis");
    assert_eq!(id, commit_id_for("k", &vh, "genesis"));
    assert_eq!(id.len(), 64);
    // Child commit binds parent id.
    let vh2 = value_hash_for(&serde_json::json!({"n":2})).unwrap();
    assert_ne!(
        commit_id_for("k", &vh2, &id),
        commit_id_for("k", &vh2, "genesis")
    );
}
#[test]
fn c2_r035_any_field_change_changes_commit_id() {
    let vh = value_hash_for(&serde_json::json!({"n":1})).unwrap();
    let base = commit_id_for("k", &vh, "p");
    assert_ne!(base, commit_id_for("k2", &vh, "p"));
    assert_ne!(
        base,
        commit_id_for(
            "k",
            &value_hash_for(&serde_json::json!({"n":2})).unwrap(),
            "p"
        )
    );
    assert_ne!(base, commit_id_for("k", &vh, "p2"));
    // Field-boundary forgery: ("ab","c") vs ("a","bc") as key/parent.
    assert_ne!(commit_id_for("ab", &vh, "c"), commit_id_for("a", &vh, "bc"));
    assert!(value_hash_for(&serde_json::json!(1.5)).is_err());
}
