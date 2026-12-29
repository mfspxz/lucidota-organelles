use ref_groq_env::handle_op;
use serde_json::json;

#[test]
fn parse_exact() {
    let out = handle_op(
        "parse",
        &json!({
            "existing": {"GROQ_MODEL": "existing-model", "OTHER": "keep"},
            "texts": ["# comment\nGROQ_API_KEY='fake-key-1'\nGROQ_MODEL=new-model\nUNLISTED=x\nnoequals\nGROQ_BASE_URL=\"https://example.invalid\"\n"]
        }),
    )
    .unwrap();
    assert_eq!(out["env"]["GROQ_API_KEY"], json!("fake-key-1"));
    // Setdefault: existing wins over file.
    assert_eq!(out["env"]["GROQ_MODEL"], json!("existing-model"));
    assert_eq!(out["env"]["OTHER"], json!("keep"));
    assert_eq!(
        out["env"]["GROQ_BASE_URL"],
        json!("https://example.invalid")
    );
    assert!(out["env"].get("UNLISTED").is_none());
}

#[test]
fn parse_precedence_and_empty_exact() {
    // `export ` prefix is honoured, first file wins, an empty value does
    // not block a later real value, and a BOM does not eat the first key.
    let out = handle_op(
        "parse",
        &json!({
            "existing": {},
            "texts": [
                "export GROQ_API_KEY=fake-export\nGROQ_MODEL=\n",
                "GROQ_API_KEY=fake-second\nGROQ_MODEL=fake-model-2\n",
                "\u{feff}GROQ_GOAL_MODEL=fake-goal\n"
            ]
        }),
    )
    .unwrap();
    assert_eq!(out["env"]["GROQ_API_KEY"], json!("fake-export"));
    assert_eq!(out["env"]["GROQ_MODEL"], json!("fake-model-2"));
    assert_eq!(out["env"]["GROQ_GOAL_MODEL"], json!("fake-goal"));
    // Whitespace around key/value and quotes strip like the Python port.
    let spaced = handle_op(
        "parse",
        &json!({"existing": {}, "texts": ["  GROQ_MODEL = \"fake-spaced\"  \n"]}),
    )
    .unwrap();
    assert_eq!(spaced["env"]["GROQ_MODEL"], json!("fake-spaced"));
}

#[test]
fn paths_exact() {
    let out = handle_op("paths", &json!({"home": "/home/fake"})).unwrap();
    assert_eq!(
        out["env_paths"],
        json!(["/home/fake/.config/lucidota/secrets.env"])
    );
    let both = handle_op(
        "paths",
        &json!({"secret_env": "/run/fake.env", "load_dotenv": "YES", "root": "/repo"}),
    )
    .unwrap();
    assert_eq!(both["env_paths"], json!(["/run/fake.env", "/repo/.env"]));
    for flag in ["1", "true", "yes", "on", "ON"] {
        let o = handle_op(
            "paths",
            &json!({"secret_env": "/run/fake.env", "load_dotenv": flag, "root": "/repo"}),
        )
        .unwrap();
        assert_eq!(o["env_paths"].as_array().unwrap().len(), 2, "{flag}");
    }
    for flag in ["", "0", "false", "off", "no"] {
        let o = handle_op(
            "paths",
            &json!({"secret_env": "/run/fake.env", "load_dotenv": flag, "root": "/repo"}),
        )
        .unwrap();
        assert_eq!(o["env_paths"], json!(["/run/fake.env"]), "{flag}");
    }
}

#[test]
fn key_file_exact() {
    let existing_wins = handle_op(
        "key_file",
        &json!({"existing": {"GROQ_API_KEY": "existing"}, "text": "  fake-new\n"}),
    )
    .unwrap();
    assert_eq!(existing_wins["env"]["GROQ_API_KEY"], json!("existing"));
    let set = handle_op(
        "key_file",
        &json!({"existing": {}, "text": "  fake-new\n"}),
    )
    .unwrap();
    assert_eq!(set["env"]["GROQ_API_KEY"], json!("fake-new"));
    let absent = handle_op("key_file", &json!({"existing": {}})).unwrap();
    assert_eq!(absent["env"], json!({}));
}

#[test]
fn parse_key_file_malformed_rejected() {
    for bad in [
        json!({"existing": "x", "texts": []}),
        json!({"existing": [], "texts": []}),
        json!({"existing": {"GROQ_API_KEY": 7}, "texts": []}),
        json!({"existing": {"OTHER": null}, "texts": []}),
        json!({"texts": []}),
        json!({"existing": {}}),
        json!({"existing": {}, "texts": [7]}),
        json!({"existing": {}, "texts": "GROQ_MODEL=x"}),
    ] {
        assert!(handle_op("parse", &bad).is_err(), "parse {bad}");
    }
    for bad in [
        json!({"existing": [], "text": "fake"}),
        json!({"existing": {"GROQ_API_KEY": 7}, "text": "fake"}),
        json!({"text": "fake"}),
        json!({"existing": {}, "text": 7}),
        json!({"existing": {}, "text": ""}),
        json!({"existing": {}, "text": "   \n"}),
        json!({"existing": {}, "text": null}),
    ] {
        assert!(handle_op("key_file", &bad).is_err(), "key_file {bad}");
    }
}

#[test]
fn paths_malformed_rejected() {
    for bad in [
        json!({}),
        json!({"home": ""}),
        json!({"home": 7}),
        json!({"home": null}),
        json!({"secret_env": ""}),
        json!({"secret_env": 7}),
        json!({"secret_env": "/run/fake.env", "load_dotenv": true, "root": "/repo"}),
        json!({"secret_env": "/run/fake.env", "load_dotenv": 1, "root": "/repo"}),
        json!({"secret_env": "/run/fake.env", "load_dotenv": "yes"}),
        json!({"secret_env": "/run/fake.env", "load_dotenv": "yes", "root": ""}),
        json!({"secret_env": "/run/fake.env", "load_dotenv": "yes", "root": 7}),
    ] {
        assert!(handle_op("paths", &bad).is_err(), "paths {bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
