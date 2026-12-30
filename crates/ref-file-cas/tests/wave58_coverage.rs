use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-fc-w58-{tag}-{}", std::process::id()));
    let dir = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    let h = Host::new();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    (h, dir)
}
fn call(
    h: &Host,
    dir: &str,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    ref_file_cas::organelle_with_dir(dir.to_string()).handle(
        &CallContext::new("t", vec!["cas.write".into()]),
        h,
        op,
        input,
    )
}
#[test]
fn valid_put_get_preserved() {
    let (h, dir) = setup("valid");
    let put = call(&h, &dir, "put", json!({"content": "abc"})).unwrap();
    assert_eq!(
        put["id"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    let got = call(&h, &dir, "get", json!({"id": put["id"]})).unwrap();
    assert_eq!(got["content"], json!("abc"));
    // Empty content remains valid.
    assert!(call(&h, &dir, "put", json!({"content": ""})).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn put_unknown_field_rejected_no_dir() {
    // name/id were silently ignored; caller believed content was named/addressed.
    let (h, dir) = setup("put-unknown");
    assert!(call(&h, &dir, "put", json!({"content": "x", "name": "f.txt"})).is_err());
    assert!(call(
        &h,
        &dir,
        "put",
        json!({"content": "x", "id": "0".repeat(64)})
    )
    .is_err());
    assert!(!std::path::Path::new(&dir).exists());
}
#[test]
fn get_unknown_field_rejected() {
    let (h, dir) = setup("get-unknown");
    let put = call(&h, &dir, "put", json!({"content": "x"})).unwrap();
    assert!(call(&h, &dir, "get", json!({"id": put["id"], "verify": false})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn manifest_schemas_closed() {
    let m = ref_file_cas::organelle().manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}
#[test]
fn manifest_id_schema_patterned() {
    let m = ref_file_cas::organelle().manifest();
    let get = m.contracts.iter().find(|c| c.op == "get").unwrap();
    assert_eq!(
        get.input_schema["properties"]["id"]["pattern"],
        json!("^[0-9a-f]{64}$")
    );
}
#[test]
fn manifest_put_schema_names_content() {
    let m = ref_file_cas::organelle().manifest();
    let put = m.contracts.iter().find(|c| c.op == "put").unwrap();
    assert_eq!(
        put.input_schema["properties"]["content"]["type"],
        json!("string")
    );
    assert_eq!(put.input_schema["required"], json!(["content"]));
    // Schema must also be closed (same defect class, put side).
    assert_eq!(put.input_schema["additionalProperties"], json!(false));
}
