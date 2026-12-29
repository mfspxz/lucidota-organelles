use ref_perceptual_dedupe::handle_op;
use serde_json::json;

#[test]
fn dhash_exact() {
    // 5>3, 3<4, 4>1, 1<2 -> bits 1010 = 10.
    let out = handle_op("dhash", &json!({"values": [5, 3, 4, 1, 2]})).unwrap();
    assert_eq!(out["hash"], json!("10"));
    assert_eq!(out["bits"], json!(4));
    // Strictly descending 10 values -> nine 1 bits = 511.
    let desc = handle_op(
        "dhash",
        &json!({"values": [10, 9, 8, 7, 6, 5, 4, 3, 2, 1]}),
    )
    .unwrap();
    assert_eq!(desc["hash"], json!("511"));
    assert_eq!(desc["bits"], json!(9));
    // Ascending and equal neighbours give 0 bits (strict >).
    let asc = handle_op("dhash", &json!({"values": [1, 2, 3]})).unwrap();
    assert_eq!(asc["hash"], json!("0"));
    let eq = handle_op("dhash", &json!({"values": [2, 2, 2]})).unwrap();
    assert_eq!(eq["hash"], json!("0"));
    assert_eq!(eq["bits"], json!(2));
}

#[test]
fn dhash_long_exact() {
    // 70 descending values -> 69 one-bits = 2^69 - 1, exact past u64.
    let values: Vec<i64> = (1..=70).rev().collect();
    let out = handle_op("dhash", &json!({"values": values})).unwrap();
    assert_eq!(out["hash"], json!("590295810358705651711"));
    assert_eq!(out["bits"], json!(69));
}

#[test]
fn phash_hamming_exact() {
    // avg 5: bits 1010 = 10. avg 2.5: bits 0011 = 3. Equal: >= avg -> 111 = 7.
    assert_eq!(
        handle_op("phash", &json!({"values": [10, 0, 10, 0]})).unwrap()["hash"],
        json!(10)
    );
    assert_eq!(
        handle_op("phash", &json!({"values": [1, 2, 3, 4]})).unwrap()["hash"],
        json!(3)
    );
    assert_eq!(
        handle_op("phash", &json!({"values": [5, 5, 5]})).unwrap()["hash"],
        json!(7)
    );
    // Mean must not overflow to inf: avg of [1e308, 1e308] is 1e308, bits 11 = 3.
    assert_eq!(
        handle_op("phash", &json!({"values": [1e308, 1e308]})).unwrap()["hash"],
        json!(3)
    );
    // 1010 xor 1001 = 0011 -> 2.
    assert_eq!(
        handle_op("hamming", &json!({"a": 10, "b": 9})).unwrap()["hamming"],
        json!(2)
    );
    assert_eq!(
        handle_op("hamming", &json!({"a": u64::MAX, "b": 0})).unwrap()["hamming"],
        json!(64)
    );
    assert_eq!(
        handle_op("hamming", &json!({"a": 0, "b": 0})).unwrap()["hamming"],
        json!(0)
    );
}

#[test]
fn cluster_exact() {
    // Greedy against cluster head only: b=7 is 3 from a=0 (joins);
    // c=63 is 6 from head a (new cluster) even though 3 from b.
    let out = handle_op(
        "cluster",
        &json!({"max_distance": 4, "hashes": {"a": 0, "b": 7, "c": 63}}),
    )
    .unwrap();
    assert_eq!(out["clusters"], json!([["a", "b"], ["c"]]));
    assert_eq!(out["n_clusters"], json!(2));
    assert_eq!(out["n_hashes"], json!(3));
    // Default max_distance 4: b=15 is 4 from a (joins), c=31 is 5 (separate).
    let dflt = handle_op(
        "cluster",
        &json!({"hashes": {"a": 0, "b": 15, "c": 31}}),
    )
    .unwrap();
    assert_eq!(dflt["clusters"], json!([["a", "b"], ["c"]]));
    let empty = handle_op("cluster", &json!({"hashes": {}})).unwrap();
    assert_eq!(empty["clusters"], json!([]));
    assert_eq!(empty["n_clusters"], json!(0));
    assert_eq!(empty["n_hashes"], json!(0));
}

#[test]
fn dhash_phash_malformed_rejected() {
    for bad in [
        json!({"values": []}),
        json!({"values": [1]}),
        json!({"values": "x"}),
        json!({"values": [1, "2"]}),
        json!({"values": [1, null]}),
        json!({}),
    ] {
        assert!(handle_op("dhash", &bad).is_err(), "dhash {bad}");
    }
    assert!(handle_op("phash", &json!({"values": []})).is_err());
    assert!(handle_op("phash", &json!({"values": "x"})).is_err());
    assert!(handle_op("phash", &json!({"values": [1, "2"]})).is_err());
    // 65 values would silently truncate to the first 64 bits.
    let many: Vec<i64> = vec![1; 65];
    assert!(handle_op("phash", &json!({"values": many})).is_err());
    let max_ok: Vec<i64> = vec![1; 64];
    assert!(handle_op("phash", &json!({"values": max_ok})).is_ok());
}

#[test]
fn hamming_cluster_malformed_rejected() {
    for bad in [
        json!({"a": -1, "b": 0}),
        json!({"a": 1.5, "b": 0}),
        json!({"a": "1", "b": 0}),
        json!({"a": 1}),
        json!({}),
    ] {
        assert!(handle_op("hamming", &bad).is_err(), "hamming {bad}");
    }
    for bad in [
        json!({"hashes": {"a": 0}, "max_distance": -1}),
        json!({"hashes": {"a": 0}, "max_distance": 1.5}),
        json!({"hashes": {"a": 0}, "max_distance": "4"}),
        json!({"hashes": {"a": 0}, "max_distance": true}),
        json!({"hashes": {"a": 0}, "max_distance": 65}),
        json!({"hashes": {"a": 0}, "max_distance": 4294967296u64}),
        json!({"hashes": {"a": "1"}}),
        json!({"hashes": {"a": -1}}),
        json!({"hashes": {"": 0}}),
        json!({"hashes": []}),
        json!({}),
    ] {
        assert!(handle_op("cluster", &bad).is_err(), "cluster {bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
