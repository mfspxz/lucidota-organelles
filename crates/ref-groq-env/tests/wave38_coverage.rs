use ref_groq_env::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"existing": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("parse", &json!({"existing": {}, "texts": [], "textz": []})).is_err());
    // Typo'd home must not be silently ignored beside secret_env.
    assert!(handle_op(
        "paths",
        &json!({"secret_env": "/run/f.env", "hom": "/home/fake"})
    )
    .is_err());
    assert!(handle_op("key_file", &json!({"existing": {}, "txt": "fake"})).is_err());
    assert!(handle_op("parse", &json!([1])).is_err());
    assert!(handle_op("paths", &json!("x")).is_err());
    assert!(handle_op("key_file", &json!(null)).is_err());
}

#[test]
fn caps_enforced() {
    let texts: Vec<_> = (0..100_001).map(|_| "GROQ_MODEL=x").collect();
    assert!(handle_op("parse", &json!({"existing": {}, "texts": texts})).is_err());
    let big = "GROQ_MODEL=".to_string() + &"x".repeat(1_000_001);
    assert!(handle_op("parse", &json!({"existing": {}, "texts": [big]})).is_err());
    let mut existing = serde_json::Map::new();
    for i in 0..100_001 {
        existing.insert(format!("K{i}"), json!("v"));
    }
    assert!(handle_op("key_file", &json!({"existing": existing})).is_err());
    let big = "k".repeat(1_000_001);
    assert!(handle_op("key_file", &json!({"existing": {}, "text": big})).is_err());
}

#[test]
fn whitespace_paths_and_flag() {
    assert!(handle_op("paths", &json!({"home": " "})).is_err());
    assert!(handle_op("paths", &json!({"secret_env": "  "})).is_err());
    assert!(handle_op(
        "paths",
        &json!({"secret_env": "/run/f.env", "load_dotenv": "yes", "root": " "})
    )
    .is_err());
    // A padded flag is the same flag, not silently off.
    let out = handle_op(
        "paths",
        &json!({"secret_env": "/run/f.env", "load_dotenv": " YES ", "root": "/repo"}),
    )
    .unwrap();
    assert_eq!(out["env_paths"], json!(["/run/f.env", "/repo/.env"]));
}

#[test]
fn exact_values() {
    // First occurrence in a file wins; quotes strip as chars; '=' inside
    // the value survives split_once; non-allowlisted keys dropped.
    let out = handle_op(
        "parse",
        &json!({"existing": {}, "texts": [
        "GROQ_MODEL=first\nGROQ_MODEL=second\nGROQ_BASE_URL=https://x.invalid/?a=b\nOTHER=no\n"]}),
    )
    .unwrap();
    assert_eq!(out["env"]["GROQ_MODEL"], json!("first"));
    assert_eq!(out["env"]["GROQ_BASE_URL"], json!("https://x.invalid/?a=b"));
    assert!(out["env"].get("OTHER").is_none());
    let out = handle_op(
        "paths",
        &json!({"home": "/home/fake", "load_dotenv": "off", "root": "/repo"}),
    )
    .unwrap();
    assert_eq!(
        out["env_paths"],
        json!(["/home/fake/.config/lucidota/secrets.env"])
    );
}

#[test]
fn defaults_preserved() {
    // Absent text/load_dotenv/root: existing passes through, secret path only.
    let out = handle_op("key_file", &json!({"existing": {"OTHER": "keep"}})).unwrap();
    assert_eq!(out["env"], json!({"OTHER": "keep"}));
    let out = handle_op(
        "parse",
        &json!({"existing": {"GROQ_MODEL": "keep"}, "texts": []}),
    )
    .unwrap();
    assert_eq!(out["env"], json!({"GROQ_MODEL": "keep"}));
    let out = handle_op("paths", &json!({"secret_env": "/run/f.env"})).unwrap();
    assert_eq!(out["env_paths"], json!(["/run/f.env"]));
}
