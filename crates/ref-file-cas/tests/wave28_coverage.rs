use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;

fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-fc-w28-{tag}-{}", std::process::id()));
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
fn exact_ids_empty_and_unicode() {
    let (h, dir) = setup("exact");
    // sha256("") known constant.
    let empty = call(&h, &dir, "put", json!({"content":""})).unwrap();
    assert_eq!(
        empty["id"],
        json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    );
    assert_eq!(empty["bytes"], json!(0));
    // sha256("abc") known constant.
    let abc = call(&h, &dir, "put", json!({"content":"abc"})).unwrap();
    assert_eq!(
        abc["id"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    let uni = call(&h, &dir, "put", json!({"content":"héllo🦀"})).unwrap();
    assert_eq!(uni["bytes"], json!("héllo🦀".len()));
    let got = call(&h, &dir, "get", json!({"id":uni["id"]})).unwrap();
    assert_eq!(got["content"], json!("héllo🦀"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_or_mistyped_content_rejected_no_dir_created() {
    let (h, dir) = setup("missing");
    for input in [
        json!({}),
        json!({"content":1}),
        json!({"content":null}),
        json!("x"),
    ] {
        assert!(call(&h, &dir, "put", input.clone()).is_err(), "{input}");
    }
    assert!(!std::path::Path::new(&dir).exists());
}

#[test]
fn oversize_content_rejected() {
    let (h, dir) = setup("oversize");
    assert!(call(&h, &dir, "put", json!({"content":"x".repeat(1_000_001)})).is_err());
    assert!(!std::path::Path::new(&dir).exists());
    let ok = call(&h, &dir, "put", json!({"content":"x".repeat(1_000_000)})).unwrap();
    assert_eq!(ok["bytes"], json!(1_000_000));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_or_uppercase_id_rejected() {
    let (h, dir) = setup("badid");
    let put = call(&h, &dir, "put", json!({"content":"abc"})).unwrap();
    let upper = put["id"].as_str().unwrap().to_ascii_uppercase();
    for id in [upper, "z".repeat(64), "a".repeat(63), "../".repeat(21)] {
        assert!(call(&h, &dir, "get", json!({"id":id})).is_err());
    }
    assert!(call(&h, &dir, "get", json!({})).is_err());
    assert!(call(&h, &dir, "get", json!({"id":1})).is_err());
    let missing = call(&h, &dir, "get", json!({"id":"0".repeat(64)})).unwrap();
    assert_eq!(missing["found"], json!(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tampered_or_non_utf8_content_is_error_not_found() {
    let (h, dir) = setup("tamper");
    let put = call(&h, &dir, "put", json!({"content":"original"})).unwrap();
    let id = put["id"].as_str().unwrap().to_string();
    std::fs::write(format!("{dir}/{id}"), "tampered").unwrap();
    assert!(call(&h, &dir, "get", json!({"id":id})).is_err());
    std::fs::write(format!("{dir}/{id}"), [0xff, 0xfe]).unwrap();
    assert!(call(&h, &dir, "get", json!({"id":id})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn symlinked_entry_refused() {
    let (h, dir) = setup("symlink");
    let put = call(&h, &dir, "put", json!({"content":"real"})).unwrap();
    let id = put["id"].as_str().unwrap().to_string();
    let outside = format!("{dir}-outside-secret");
    std::fs::write(&outside, "secret").unwrap();
    std::fs::remove_file(format!("{dir}/{id}")).unwrap();
    std::os::unix::fs::symlink(&outside, format!("{dir}/{id}")).unwrap();
    assert!(call(&h, &dir, "get", json!({"id":id})).is_err());
    // put must not write through the symlink either.
    assert!(call(&h, &dir, "put", json!({"content":"real"})).is_err());
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
    let _ = std::fs::remove_file(&outside);
    let _ = std::fs::remove_dir_all(&dir);
}
