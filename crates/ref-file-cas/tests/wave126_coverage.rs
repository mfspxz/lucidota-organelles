use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;

fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-fc-w126-{tag}-{}", std::process::id()));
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
fn valid_put_get_preserved_wave126() {
    let (h, dir) = setup("valid");
    let put = call(&h, &dir, "put", json!({"content": "héllo 🌍"})).unwrap();
    assert_eq!(put["bytes"], json!("héllo 🌍".len()));
    let again = call(&h, &dir, "put", json!({"content": "héllo 🌍"})).unwrap();
    assert_eq!(again["id"], put["id"]);
    let got = call(&h, &dir, "get", json!({"id": put["id"]})).unwrap();
    assert_eq!(got["found"], json!(true));
    assert_eq!(got["content"], json!("héllo 🌍"));
    let missing = call(&h, &dir, "get", json!({"id": "0".repeat(64)})).unwrap();
    assert_eq!(missing["found"], json!(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn manifest_get_is_read_only_and_put_write() {
    // get declared mutation_class null while the module doc and the
    // authority default say ReadOnly; schema-handler drift.
    let (h, dir) = setup("manifest");
    let o = ref_file_cas::organelle_with_dir(dir.clone());
    let m = serde_json::to_value(o.manifest()).unwrap();
    let contracts = m["contracts"].as_array().unwrap();
    let get = contracts.iter().find(|c| c["op"] == "get").unwrap();
    let put = contracts.iter().find(|c| c["op"] == "put").unwrap();
    assert_eq!(get["mutation_class"], json!("read_only"), "{get}");
    assert_eq!(put["mutation_class"], json!("write"), "{put}");
    assert_eq!(
        put["input_schema"]["properties"]["content"]["maxLength"],
        json!(1_000_000)
    );
    assert_eq!(
        get["input_schema"]["properties"]["id"]["pattern"],
        json!("^[0-9a-f]{64}$")
    );
    let _ = h;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_vs_mistyped_fields_distinct() {
    // Missing, null and mistyped content/id all collapsed into one
    // "required string" message.
    let (h, dir) = setup("fields");
    let missing = call(&h, &dir, "put", json!({})).unwrap_err();
    let mistyped = call(&h, &dir, "put", json!({"content": 42})).unwrap_err();
    let null = call(&h, &dir, "put", json!({"content": null})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    assert!(
        null.message.contains("must be a string"),
        "{}",
        null.message
    );
    assert_ne!(missing.message, mistyped.message);
    let missing = call(&h, &dir, "get", json!({})).unwrap_err();
    let mistyped = call(&h, &dir, "get", json!({"id": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    assert!(
        !std::path::Path::new(&dir).exists(),
        "rejected put created the store dir"
    );
}

#[test]
fn malformed_id_is_rejected_not_denied() {
    // A caller-supplied malformed id is a validation rejection, not
    // an authority denial.
    let (h, dir) = setup("badid");
    for id in ["../evil", &"A".repeat(64), &"g".repeat(64), "abc"] {
        let e = call(&h, &dir, "get", json!({"id": id})).unwrap_err();
        assert_eq!(e.code, "rejected", "{id}: {} {}", e.code, e.message);
        assert!(e.message.contains("malformed"), "{}", e.message);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn echo_masks_extended_invisibles_and_marks_truncation() {
    // Variation selectors, tag chars, Hangul fillers and U+206A
    // leaked raw through the bounded echo; truncation was unmarked.
    let (h, dir) = setup("echo");
    let mut input = serde_json::Map::new();
    input.insert("content".into(), json!("x"));
    input.insert(
        format!(
            "evil\u{fe0f}\u{e0041}\u{3164}\u{115f}\u{206a}\u{34f}\u{61c}{}",
            "y".repeat(5000)
        ),
        json!(2),
    );
    let e = call(&h, &dir, "put", Value::Object(input)).unwrap_err();
    for c in [
        '\u{fe0f}',
        '\u{e0041}',
        '\u{3164}',
        '\u{115f}',
        '\u{206a}',
        '\u{34f}',
        '\u{61c}',
    ] {
        assert!(!e.message.contains(c), "leaked {c:?}: {:?}", e.message);
    }
    assert!(
        e.message.contains("...") || e.message.contains('…'),
        "truncation unmarked: {:?}",
        e.message
    );
    assert!(e.message.len() < 200, "{}", e.message.len());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn get_refuses_symlinked_store_dir_and_blank_dir() {
    // put approves the dir against write roots, but get joined the
    // raw dir: a symlinked store dir read entries from outside the
    // approved roots. A blank dir silently meant the process cwd.
    let (h, dir) = setup("linkdir");
    let put = call(&h, &dir, "put", json!({"content": "secret"})).unwrap();
    let mut link = std::env::temp_dir();
    link.push(format!("organelle-fc-w126-link-{}", std::process::id()));
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let e = call(&h, &link.to_string_lossy(), "get", json!({"id": put["id"]})).unwrap_err();
    assert_eq!(e.code, "denied", "{} {}", e.code, e.message);
    let e = call(&h, "", "get", json!({"id": put["id"]})).unwrap_err();
    assert!(
        e.message.contains("blank") || e.message.contains("misconfigur"),
        "{}",
        e.message
    );
    let e = call(&h, "  ", "put", json!({"content": "x"})).unwrap_err();
    assert!(
        e.message.contains("blank") || e.message.contains("misconfigur"),
        "{}",
        e.message
    );
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(&dir);
}
