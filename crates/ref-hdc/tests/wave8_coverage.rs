use ref_hdc::{bind, bundle, handle_op, hdc_similarity, permute, random_vector, symbol_vector};
use serde_json::json;

#[test]
fn random_vector_matches_cpython_seed42() {
    assert_eq!(
        random_vector(16, Some(42)),
        vec![1, -1, -1, 1, -1, -1, -1, -1, 1, -1, 1, 1, 1, 1, -1, 1]
    );
    assert_eq!(random_vector(16, Some(42)), random_vector(16, Some(42)));
    assert_ne!(random_vector(16, Some(42)), random_vector(16, Some(43)));
    assert_eq!(random_vector(0, Some(42)), Vec::<i64>::new());
}

#[test]
fn symbol_vector_exact_cat() {
    assert_eq!(
        symbol_vector("cat", 16),
        vec![-1, -1, -1, 1, 1, -1, -1, 1, -1, -1, 1, -1, 1, 1, 1, -1]
    );
    assert_eq!(symbol_vector("cat", 16), symbol_vector("cat", 16));
    let v = handle_op("symbol_vector", &json!({"symbol":"cat","dim":4})).unwrap();
    assert_eq!(v["vector"], json!([-1, -1, -1, 1]));
    assert_eq!(v["dim"], json!(4));
}

#[test]
fn bind_exact_errors_and_overflow() {
    assert_eq!(bind(&[1, -1, 1], &[-1, -1, 1]).unwrap(), vec![-1, 1, 1]);
    // Bind is its own inverse on bipolar vectors.
    let a = random_vector(64, Some(7));
    let b = random_vector(64, Some(8));
    assert_eq!(bind(&bind(&a, &b).unwrap(), &b).unwrap(), a);
    assert!(bind(&[1], &[1, -1]).is_err());
    // Defect: i64 overflow panicked in debug / wrapped in release.
    assert!(bind(&[i64::MAX], &[2]).is_err());
}

#[test]
fn bundle_majority_tie_and_errors() {
    assert_eq!(
        bundle(&[vec![1, 1, -1], vec![1, -1, -1], vec![-1, 1, 1]]).unwrap(),
        vec![1, 1, -1]
    );
    // Tie sums to 0 -> +1 per contract.
    assert_eq!(bundle(&[vec![1, -1], vec![-1, 1]]).unwrap(), vec![1, 1]);
    assert!(bundle(&[]).is_err());
    assert!(bundle(&[vec![1], vec![1, -1]]).is_err());
    // wave80: i128 sums — MAX+1 majority sign is finite, no longer
    // rejected as overflow (pre-existing assertion encoded the defect).
    assert_eq!(bundle(&[vec![i64::MAX], vec![1]]).unwrap(), vec![1]);
}

#[test]
fn permute_exact_shifts() {
    assert_eq!(permute(&[1, 2, 3, 4], 1), vec![4, 1, 2, 3]);
    assert_eq!(permute(&[1, 2, 3, 4], -1), vec![2, 3, 4, 1]);
    assert_eq!(permute(&[1, 2, 3, 4], 4), vec![1, 2, 3, 4]);
    assert_eq!(permute(&[1, 2, 3, 4], 6), vec![3, 4, 1, 2]);
    assert_eq!(permute(&[], 3), Vec::<i64>::new());
    // Permute preserves similarity under a common shift.
    let a = random_vector(32, Some(1));
    let b = random_vector(32, Some(2));
    assert_eq!(
        hdc_similarity(&permute(&a, 5), &permute(&b, 5)).unwrap(),
        hdc_similarity(&a, &b).unwrap()
    );
}

#[test]
fn similarity_exact_and_op_errors() {
    assert_eq!(
        hdc_similarity(&[1, -1, 1, -1], &[1, -1, -1, -1]).unwrap(),
        0.5
    );
    assert_eq!(hdc_similarity(&[1, -1], &[1, -1]).unwrap(), 1.0);
    assert_eq!(hdc_similarity(&[1, -1], &[-1, 1]).unwrap(), -1.0);
    assert!(hdc_similarity(&[], &[]).is_err());
    assert!(hdc_similarity(&[1], &[1, -1]).is_err());
    let v = handle_op("similarity", &json!({"a":[1,-1],"b":[1,1]})).unwrap();
    assert_eq!(v["similarity"].as_f64().unwrap(), 0.0);
    assert!(handle_op("random_vector", &json!({"dim":2000000,"seed":1})).is_err());
    assert!(handle_op("random_vector", &json!({"dim":4})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
