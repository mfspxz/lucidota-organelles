use luci2ota_forge::command::{dispatch, run_op};
use luci2ota_forge::model::{FleetSpec, NodeHardware, NodeKind};
use luci2ota_forge::{generate_fleet_bundle, preset_just_works, recommend_node_profile};
use serde_json::json;

fn hw(name: &str, kind: NodeKind) -> NodeHardware {
    NodeHardware {
        name: name.into(),
        kind,
        ram_mb: 4096,
        disk_gb: 128,
        has_gpu: false,
        always_online: false,
        trusted_host: true,
    }
}

#[test]
fn valid_semantics_preserved() {
    let preset = preset_just_works();
    assert_eq!(preset.fleet_name, "just-works");
    let bundle = generate_fleet_bundle(&preset).unwrap();
    assert!(bundle.files.contains_key("luci2ota-fleet.toml"));
    assert!(bundle.files.contains_key("docs/MANUAL.md"));
    let again = generate_fleet_bundle(&preset).unwrap();
    assert_eq!(bundle.bundle_digest, again.bundle_digest);
    let summary = run_op("bundle", &json!({})).unwrap();
    assert_eq!(summary["fleet_name"], json!("just-works"));
}

#[test]
fn fleet_name_cannot_inject_wrangler_json() {
    let mut fleet = preset_just_works();
    fleet.fleet_name = "x\", \"evil\": \"1".into();
    fleet.nodes = vec![recommend_node_profile(
        &hw("cf", NodeKind::CloudflareWorkersPaid),
        false,
    )];
    let bundle = generate_fleet_bundle(&fleet).unwrap();
    let wrangler = &bundle.files["spines/cloudflare/wrangler.jsonc"];
    let parsed: serde_json::Value =
        serde_json::from_str(wrangler).expect("wrangler config must stay valid JSON");
    assert!(parsed.get("evil").is_none(), "injected key: {wrangler}");
    let name = parsed["name"].as_str().unwrap();
    assert!(
        name.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
        "worker name {name:?} not a valid slug"
    );
}

#[test]
fn spine_identity_collisions_rejected() {
    // Two Cloudflare nodes would overwrite one shared spine.
    let fleet = FleetSpec {
        fleet_name: "f".into(),
        nodes: vec![
            recommend_node_profile(&hw("cf1", NodeKind::CloudflareWorkersPaid), false),
            recommend_node_profile(&hw("cf2", NodeKind::CloudflareWorkersPaid), false),
        ],
    };
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "cloudflare spine overwrite"
    );
    // Case-insensitive node-name collision overwrites spines on
    // case-insensitive filesystems.
    let fleet = FleetSpec {
        fleet_name: "f".into(),
        nodes: vec![
            recommend_node_profile(&hw("Node-A", NodeKind::LinuxLaptop), false),
            recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false),
        ],
    };
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "case collision accepted"
    );
}

#[test]
fn recommend_validates_hardware_and_untrusted() {
    let bad_ram = json!({"hardware": {"name": "n", "kind": "linux_laptop", "ram_mb": 0,
        "disk_gb": 128, "has_gpu": false, "always_online": false, "trusted_host": true}});
    assert!(
        run_op("recommend", &bad_ram).is_err(),
        "ram_mb 0 recommended"
    );
    let bad_name = json!({"hardware": {"name": "../evil", "kind": "linux_laptop", "ram_mb": 4096,
        "disk_gb": 128, "has_gpu": false, "always_online": false, "trusted_host": true}});
    assert!(
        run_op("recommend", &bad_name).is_err(),
        "unsafe name recommended"
    );
    // Untrusted Android/Cloudflare recommendations must themselves
    // be bundle-valid (no Operator principal / operator chat).
    for kind in [NodeKind::AndroidDevice, NodeKind::CloudflareWorkersPaid] {
        let mut h = hw("n1", kind);
        h.trusted_host = false;
        let node = recommend_node_profile(&h, false);
        assert!(!node.enable_operator_chat_ws, "{kind:?} untrusted chat ws");
        let fleet = FleetSpec {
            fleet_name: "f".into(),
            nodes: vec![node],
        };
        assert!(
            generate_fleet_bundle(&fleet).is_ok(),
            "{kind:?} recommendation not bundle-valid"
        );
    }
}

#[test]
fn zzz_dispatch_deep_input_no_stack_overflow() {
    let mut v = json!(1);
    for _ in 0..20_000 {
        v = serde_json::Value::Array(vec![v]);
    }
    // Construct directly: json!({"x": v}) would serialize v
    // recursively and overflow in the fixture itself.
    let mut map = serde_json::Map::new();
    map.insert("x".to_string(), v);
    let input = serde_json::Value::Object(map);
    let out = dispatch("preset", &input);
    assert_eq!(out["ok"], json!(false));
    assert_eq!(out["receipt_hash"].as_str().unwrap().len(), 64);
    std::mem::forget(input);
}

#[test]
fn echoes_bounded_order_and_receipt_canonical() {
    let huge = format!("{}\u{202e}", "x".repeat(5000));
    let e = run_op(&huge, &json!({})).unwrap_err();
    assert!(e.len() <= 320, "op echo {} chars", e.len());
    assert!(!e.contains('\u{202e}'));
    // Mistyped scalar is reported before the expensive/invalid fleet.
    let e = run_op(
        "bundle",
        &json!({"fleet": {"fleet_name": "", "nodes": []}, "full": "yes"}),
    )
    .unwrap_err();
    assert!(e.contains("full"), "validation order masked scalar: {e}");
    // Receipt canonical form: 1 and 1.0 are the same number.
    let a = dispatch("preset", &json!({"n": 1}));
    let b = dispatch("preset", &json!({"n": 1.0}));
    assert_eq!(a["receipt_hash"], b["receipt_hash"]);
    // CLI: duplicate flags are not silently last-wins.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_luci2ota-forge"))
        .args(["call", "--op", "preset", "--op", "preset", "--input", "{}"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "duplicate --op accepted");
}
