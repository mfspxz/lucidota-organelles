use ref_seen_dedup::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-seen-dedup"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = ["{\"op\":\"", op, "\"}"].concat();
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave114() {
    let v = handle_op(
        "normalize_url",
        &json!({"url":"HTTP://EXAMPLE.com:80/a?utm_source=x&b=1#frag"}),
    )
    .unwrap();
    assert_eq!(v["url"], "http://example.com/a?b=1");
    let v = handle_op("check", &json!({"ids":["a".repeat(64)]})).unwrap();
    assert_eq!(v["results"][0]["new"], true);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave114() {
    manifest_file_current("seen-dedup.v1.json");
    assert_eq!(schema(0, "title")["maxLength"], json!(1000000));
    assert_eq!(schema(0, "url")["maxLength"], json!(1000000));
    assert_eq!(schema(2, "subject")["maxLength"], json!(4096));
    assert_eq!(schema(3, "text")["maxLength"], json!(10000000));
    assert_eq!(schema(3, "mode")["enum"], json!(["krx", "triple"]));
    assert_eq!(schema(3, "mode")["default"], json!("krx"));
    assert_eq!(schema(4, "ids")["items"]["type"], json!("string"));
    assert_eq!(schema(4, "ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(4, "seen")["items"]["type"], json!("string"));
}
#[test]
fn binary_surface_bounded_wave114() {
    binary_bundle(
        br#"{"op":"normalize_url","input":{"url":"http://e.com/a"}}"#,
        "normalize_url",
    );
}
#[test]
fn canonical_identity_wave114() {
    // Bidi/invisible lookalikes passed the controls-only identity check.
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(handle_op("check", &json!({"ids":[id]})).is_err(), "{id:?}");
        assert!(
            handle_op(
                "triple_id",
                &json!({"subject":id,
            "verb":"v","object":"o"})
            )
            .is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn normalize_url_canonical_gaps_wave114() {
    // Userinfo is case-sensitive: lowercasing the whole authority
    // merged distinct credentials into one identity.
    let v = handle_op(
        "normalize_url",
        &json!({"url":"http://User:Pass@EXAMPLE.com:08080/a"}),
    )
    .unwrap();
    assert_eq!(v["url"], "http://User:Pass@example.com:8080/a", "{v}");
    // Dot segments resolve (url crate semantics).
    let v = handle_op("normalize_url", &json!({"url":"http://e.com/a/b/../c/./d"})).unwrap();
    assert_eq!(v["url"], "http://e.com/a/c/d", "{v}");
    let v = handle_op("normalize_url", &json!({"url":"http://e.com/../a"})).unwrap();
    assert_eq!(v["url"], "http://e.com/a", "{v}");
}
#[test]
fn item_id_canonical_escape_wave114() {
    // Canonical JSON claimed serde escaping but \b/\f were emitted
    // as \u0008/\u000c, changing the id vs the serde canonical form.
    let v = handle_op(
        "item_id",
        &json!({"title":"a\u{8}b\u{c}c",
        "url":"http://e.com/","summary":"s"}),
    )
    .unwrap();
    let canon = v["canonical"].as_str().unwrap();
    assert!(canon.contains("a\\bb\\fc"), "{canon}");
    assert!(!canon.contains("\\u0008"), "{canon}");
}
