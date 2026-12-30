//! Wave68: closed schemas, padded paths, empty existing placeholder,
//! key-file internal whitespace.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_groq_env::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "parse",
        &json!({"existing":{"OTHER":"keep"},"texts":["GROQ_MODEL=m1\nOTHER=no\n"]}),
    )
    .unwrap();
    assert_eq!(out["env"]["GROQ_MODEL"], "m1");
    assert_eq!(out["env"]["OTHER"], "keep");
    let p = handle_op("paths", &json!({"home":"/home/fake"})).unwrap();
    assert_eq!(
        p["env_paths"],
        json!(["/home/fake/.config/lucidota/secrets.env"])
    );
    let k = handle_op(
        "key_file",
        &json!({"existing":{"GROQ_API_KEY":"first"},"text":"second"}),
    )
    .unwrap();
    assert_eq!(k["env"]["GROQ_API_KEY"], "first");
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let parse = &manifest().contracts[0].input_schema;
    assert_eq!(parse["properties"]["texts"]["maxItems"], 100000);
    assert!(parse["properties"].get("existing").is_some());
    let paths = &manifest().contracts[1].input_schema;
    for f in ["home", "secret_env", "load_dotenv", "root"] {
        assert!(paths["properties"].get(f).is_some(), "paths {f}");
    }
    assert!(manifest().contracts[2].input_schema["properties"]
        .get("text")
        .is_some());
}
#[test]
fn padded_paths_rejected() {
    assert!(handle_op("paths", &json!({"home":"/home/fake "})).is_err());
    assert!(handle_op("paths", &json!({"secret_env":" /run/f.env"})).is_err());
    assert!(handle_op(
        "paths",
        &json!({"secret_env":"/run/f.env","load_dotenv":"yes","root":"/repo "})
    )
    .is_err());
}
#[test]
fn empty_existing_placeholder_does_not_block() {
    // Same rule the parse loop already applies to empty values in
    // later files: an empty placeholder must not setdefault-block a
    // real value arriving from the caller-supplied existing map.
    let out = handle_op(
        "parse",
        &json!({"existing":{"GROQ_MODEL":""},"texts":["GROQ_MODEL=real\n"]}),
    )
    .unwrap();
    assert_eq!(out["env"]["GROQ_MODEL"], "real");
    let k = handle_op(
        "key_file",
        &json!({"existing":{"GROQ_API_KEY":"  "},"text":"realkey"}),
    )
    .unwrap();
    assert_eq!(k["env"]["GROQ_API_KEY"], "realkey");
}
#[test]
fn key_file_internal_whitespace_rejected() {
    assert!(handle_op("key_file", &json!({"existing":{},"text":"abc def"})).is_err());
    assert!(handle_op(
        "key_file",
        &json!({"existing":{},"text":"abc\nGROQ_MODEL=x"})
    )
    .is_err());
}
#[test]
fn guard_padded_flag_and_absent_defaults() {
    // Padded load_dotenv flag stays the same flag (pinned wave38).
    let out = handle_op(
        "paths",
        &json!({"secret_env":"/run/f.env","load_dotenv":" YES ","root":"/repo"}),
    )
    .unwrap();
    assert_eq!(out["env_paths"], json!(["/run/f.env", "/repo/.env"]));
    let k = handle_op("key_file", &json!({"existing":{"OTHER":""}})).unwrap();
    assert_eq!(k["env"], json!({"OTHER":""}));
}
