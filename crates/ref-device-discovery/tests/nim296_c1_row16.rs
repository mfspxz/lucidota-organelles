//! NIM-296 C1 row16 adjudication pin (P074): canonical JSON is
//! key-order independent; unsigned/wrong-format advertisement is
//! refused (negative control — caller-asserted authority defect).
use ref_device_discovery::{canonical_json, verify_advertisement, ADVERTISEMENT_FORMAT};

#[test]
fn row16_canonical_json_key_order_independent() {
    let a = serde_json::json!({"b": 1, "a": [2, 3]});
    let b = serde_json::json!({"a": [2, 3], "b": 1});
    assert_eq!(canonical_json(&a).unwrap(), canonical_json(&b).unwrap());
    let c = serde_json::json!({"a": [2, 3], "b": 2});
    assert_ne!(canonical_json(&a).unwrap(), canonical_json(&c).unwrap());
}

#[test]
fn row16_unsigned_advertisement_refused() {
    let unsigned = serde_json::json!({"format": ADVERTISEMENT_FORMAT, "devices": []});
    assert!(verify_advertisement(&unsigned).is_err());
    let wrong = serde_json::json!({"format": "other/1", "signature": {}});
    assert!(verify_advertisement(&wrong).is_err());
}
