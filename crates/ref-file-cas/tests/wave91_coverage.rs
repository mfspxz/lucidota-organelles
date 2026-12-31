use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-fc-w91-{tag}-{}", std::process::id()));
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
#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}
#[test]
fn valid_put_get_preserved_wave91() {
    let (h, dir) = setup("valid");
    let put = call(&h, &dir, "put", json!({"content": "héllo"})).unwrap();
    let got = call(&h, &dir, "get", json!({"id": put["id"]})).unwrap();
    assert_eq!(got["content"], json!("héllo"));
    assert!(call(&h, &dir, "put", json!({"content": ""})).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn unknown_op_and_field_echoes_bounded_masked() {
    let (h, dir) = setup("echo");
    let e = call(
        &h,
        &dir,
        &format!("put\u{1}{}", "x".repeat(5000)),
        json!({"content": "x"}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{1}'), "{:?}", e.message);
    let mut input = serde_json::Map::new();
    input.insert("content".into(), json!("x"));
    input.insert(format!("evil\u{202e}{}", "y".repeat(5000)), json!(2));
    let e = call(&h, &dir, "put", Value::Object(input)).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn put_writes_private_atomic_entry() {
    // Entries were written directly at the final name with default
    // permissions: world-readable, partial file visible to readers.
    let (h, dir) = setup("atomic");
    let put = call(&h, &dir, "put", json!({"content": "secret-ish"})).unwrap();
    let id = put["id"].as_str().unwrap().to_string();
    let path = std::path::Path::new(&dir).join(&id);
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    // Overwriting a corrupt entry repairs it and stays private.
    std::fs::write(&path, "corrupt").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    call(&h, &dir, "put", json!({"content": "secret-ish"})).unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    let got = call(&h, &dir, "get", json!({"id": id})).unwrap();
    assert_eq!(got["content"], json!("secret-ish"));
    // No temp residue left in the store.
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn store_dir_created_private() {
    let (h, dir) = setup("dir-mode");
    call(&h, &dir, "put", json!({"content": "x"})).unwrap();
    #[cfg(unix)]
    assert_eq!(mode(std::path::Path::new(&dir)), 0o700);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn content_cap_counts_chars_not_bytes() {
    // Schema maxLength counts characters; the handler counted bytes,
    // rejecting schema-valid multibyte content at the boundary.
    let (h, dir) = setup("chars");
    let content = "é".repeat(600_000); // 600k chars, 1.2M bytes
    let put = call(&h, &dir, "put", json!({"content": content})).unwrap();
    let got = call(&h, &dir, "get", json!({"id": put["id"]})).unwrap();
    assert_eq!(got["content"].as_str().unwrap().chars().count(), 600_000);
    // Over the char cap still rejected.
    let too_many = "é".repeat(1_000_001);
    assert!(call(&h, &dir, "put", json!({"content": too_many})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn non_object_input_rejected_as_object() {
    let (h, dir) = setup("shape");
    for (op, input) in [
        ("put", json!(["x"])),
        ("put", json!("x")),
        ("get", json!([1])),
        ("get", json!(null)),
    ] {
        let e = call(&h, &dir, op, input.clone()).unwrap_err();
        assert!(
            e.message.contains("object"),
            "{op} {input} -> {}",
            e.message
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
