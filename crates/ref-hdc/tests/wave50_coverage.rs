use ref_hdc::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("bind", &json!({"a":[1,-1],"b":[-1,-1]})).unwrap();
    assert_eq!(v["vector"], json!([-1, 1]));
    let v = handle_op("similarity", &json!({"a":[1,-1],"b":[1,1]})).unwrap();
    assert_eq!(v["similarity"], 0.0);
    let v = handle_op("permute", &json!({"vector":[1,2,3],"shifts":1})).unwrap();
    assert_eq!(v["vector"], json!([3, 1, 2]));
    let v = handle_op("symbol_vector", &json!({"symbol":"cat","dim":4})).unwrap();
    assert_eq!(v["dim"], 4);
}
#[test]
fn unknown_fields_and_irrelevant_dim() {
    assert!(handle_op("bind", &json!({"a":[1],"b":[1],"bogus":1})).is_err());
    // dim irrelevant on bind but a huge dim rejected a valid bind.
    assert!(
        handle_op("bind", &json!({"a":[1],"b":[1],"dim":2000000})).is_err(),
        "dim not an allowed bind field"
    );
    assert!(
        handle_op("random_vector", &json!({"seed":1,"dimm":4})).is_err(),
        "typo dim"
    );
    assert!(handle_op("bind", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn dim_mistyped_and_zero() {
    assert!(handle_op("random_vector", &json!({"seed":1,"dim":"4"})).is_err());
    assert!(handle_op("random_vector", &json!({"seed":1,"dim":-4})).is_err());
    assert!(handle_op("random_vector", &json!({"seed":1,"dim":4.5})).is_err());
    assert!(
        handle_op("random_vector", &json!({"seed":1,"dim":0})).is_err(),
        "vacuous"
    );
    assert!(handle_op("symbol_vector", &json!({"symbol":"cat","dim":0})).is_err());
}
#[test]
fn symbol_identity_and_shifts_mistyped() {
    assert!(handle_op("symbol_vector", &json!({"symbol":"","dim":4})).is_err());
    assert!(handle_op("symbol_vector", &json!({"symbol":" cat","dim":4})).is_err());
    assert!(handle_op("permute", &json!({"vector":[1,-1],"shifts":"2"})).is_err());
    assert!(handle_op("permute", &json!({"vector":[1,-1],"shifts":1.5})).is_err());
}
#[test]
fn bipolar_domain_and_vacuous() {
    assert!(handle_op("bind", &json!({"a":[2],"b":[1]})).is_err());
    assert!(handle_op("bundle", &json!({"vectors":[[0,1]]})).is_err());
    assert!(
        handle_op("similarity", &json!({"a":[100],"b":[100]})).is_err(),
        "similarity 10000"
    );
    assert!(handle_op("bind", &json!({"a":[],"b":[]})).is_err());
    assert!(handle_op("bundle", &json!({"vectors":[[]]})).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let big = vec![1i64; 100_001];
    assert!(handle_op("bind", &json!({"a":big,"b":big})).is_err());
    let many: Vec<Vec<i64>> = (0..100_001).map(|_| vec![1]).collect();
    assert!(handle_op("bundle", &json!({"vectors":many})).is_err());
    // Work cap: 2000 vectors x 10000 dim = 20M element ops.
    let work: Vec<Vec<i64>> = (0..2000).map(|_| vec![1i64; 10_000]).collect();
    assert!(handle_op("bundle", &json!({"vectors":work})).is_err());
    let big = "a".repeat(1_000_001);
    assert!(handle_op("symbol_vector", &json!({"symbol":big,"dim":4})).is_err());
}
