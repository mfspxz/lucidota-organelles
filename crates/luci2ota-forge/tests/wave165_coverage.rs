// Wave165: luci2ota-forge 29 -> 35. Composition: 1 guard + 5 defect.
use luci2ota_forge::command::{dispatch_line, run_op};
use luci2ota_forge::model::{DeploymentBundle, FleetSpec, NodeHardware, NodeKind};
use luci2ota_forge::{
    forge_manifest, forge_organelle, generate_fleet_bundle, preset_just_works,
    recommend_node_profile,
};
use organelle_host::{CallContext, Host};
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
fn guard_valid_semantics_preserved() {
    let preset = preset_just_works();
    let b1 = generate_fleet_bundle(&preset).unwrap();
    let b2 = generate_fleet_bundle(&preset).unwrap();
    assert_eq!(b1.bundle_digest, b2.bundle_digest);
    assert!(run_op("preset", &json!({})).is_ok());
    let node = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    assert!(generate_fleet_bundle(&FleetSpec {
        fleet_name: "fleet".into(),
        nodes: vec![node],
    })
    .is_ok());
    // A forge-issued bundle round-trips through serde.
    let v = serde_json::to_value(&b1).unwrap();
    assert!(serde_json::from_value::<DeploymentBundle>(v).is_ok());
}

#[test]
fn extended_invisible_supplement_and_space_lookalikes_rejected() {
    // U+E0100..U+E01EF (variation selectors supplement) and unicode
    // space separators minted lookalike fleet/policy identities and
    // leaked through echoes; the wave128 set stopped at U+E007F.
    let node = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    for fleet_name in [
        "fleet\u{e0100}",
        "fleet\u{e01ef}",
        "my\u{a0}fleet",
        "my\u{2003}fleet",
    ] {
        let fleet = FleetSpec {
            fleet_name: fleet_name.into(),
            nodes: vec![node.clone()],
        };
        assert!(
            generate_fleet_bundle(&fleet).is_err(),
            "fleet name {fleet_name:?} accepted"
        );
    }
    let mut n = node.clone();
    let mut second = n.policies[0].clone();
    second.subject = format!("{}\u{e0100}", second.subject);
    n.policies.push(second);
    assert!(
        generate_fleet_bundle(&FleetSpec {
            fleet_name: "fleet".into(),
            nodes: vec![n],
        })
        .is_err(),
        "U+E0100 policy subject bundled"
    );
    let out = dispatch_line("{\"op\":\"preset\\u{e0100}\\u{a0}\",\"input\":{}}");
    let error = out["error"].as_str().unwrap_or_default();
    assert!(
        !error.contains('\u{e0100}') && !error.contains('\u{a0}'),
        "dispatch echo leaked invisibles: {error}"
    );
    // The organelle wrapper echoed unknown ops raw and unbounded.
    let org = forge_organelle();
    let h = Host::new();
    let err = org
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            &format!("preset\u{e0100}{}", "x".repeat(200)),
            json!({}),
        )
        .unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}') && err.message.contains('\u{2026}'),
        "organelle echo leaked/unbounded: {}",
        err.message
    );
}

#[test]
fn field_shapes_named_and_null_distinct() {
    // Non-object input, unknown fields and mistyped/null fields did
    // not name the actual JSON shape; missing vs null conflated.
    let e = run_op("preset", &json!([])).unwrap_err();
    assert!(e.contains("array"), "{e}");
    let e = run_op("preset", &json!({"bogus": [1]})).unwrap_err();
    assert!(e.contains("bogus") && e.contains("array"), "{e}");
    let e = run_op("recommend", &json!({"cloud_peer_present": null})).unwrap_err();
    assert!(e.contains("null"), "{e}");
    let e = run_op("recommend", &json!({"cloud_peer_present": "yes"})).unwrap_err();
    assert!(e.contains("string"), "{e}");
    let missing = run_op("recommend", &json!({})).unwrap_err();
    let null = run_op("recommend", &json!({"hardware": null})).unwrap_err();
    assert!(missing.contains("missing"), "{missing}");
    assert!(null.contains("null"), "{null}");
    let e = run_op("bundle", &json!({"full": 1})).unwrap_err();
    assert!(e.contains("number"), "{e}");
    let e = run_op("bundle", &json!({"fleet": null})).unwrap_err();
    assert!(e.contains("null"), "{e}");
    // Envelope shapes.
    let out = dispatch_line("[1,2]");
    assert!(
        out["error"].as_str().unwrap_or_default().contains("array"),
        "{out}"
    );
    let out = dispatch_line("{\"op\":\"preset\",\"input\":{},\"bogus\":true}");
    let e = out["error"].as_str().unwrap_or_default();
    assert!(e.contains("bogus") && e.contains("boolean"), "{e}");
    let out = dispatch_line("{\"op\":null,\"input\":{}}");
    assert!(
        out["error"].as_str().unwrap_or_default().contains("null"),
        "{out}"
    );
    let out = dispatch_line("{\"op\":42,\"input\":{}}");
    assert!(
        out["error"].as_str().unwrap_or_default().contains("number"),
        "{out}"
    );
    let out = dispatch_line("{\"op\":\"preset\",\"input\":null}");
    assert!(
        out["error"].as_str().unwrap_or_default().contains("null"),
        "{out}"
    );
}

#[test]
fn envelope_duplicate_json_keys_rejected() {
    // Duplicate object keys were silently last-wins in dispatch_line
    // (and the argv --input parse), so the executed op/input could
    // differ from the first-written one a reviewer read.
    for line in [
        "{\"op\":\"preset\",\"op\":\"bundle\",\"input\":{}}",
        "{\"op\":\"bundle\",\"input\":{\"full\":true,\"full\":false}}",
        "{\"op\":\"recommend\",\"input\":{\"hardware\":{\"name\":\"a\",\"name\":\"b\"}}}",
    ] {
        let out = dispatch_line(line);
        assert_eq!(out["ok"], json!(false), "duplicate keys accepted: {line}");
        assert!(
            out["error"]
                .as_str()
                .unwrap_or_default()
                .contains("duplicate"),
            "{out}"
        );
    }
    assert_eq!(
        dispatch_line("{\"op\":\"preset\",\"input\":{}}")["ok"],
        json!(true)
    );
}

#[test]
fn manifest_declares_strict_and_bundle_items_typed() {
    let m = forge_manifest();
    assert!(m.description.contains("strict"), "{}", m.description);
    for c in &m.contracts {
        assert!(
            c.description.contains("strict"),
            "{}: {}",
            c.op,
            c.description
        );
    }
    let bundle = m.contracts.iter().find(|c| c.op == "bundle").unwrap();
    let items = &bundle.input_schema["properties"]["fleet"]["properties"]["nodes"]["items"];
    assert_eq!(items["additionalProperties"], json!(false), "{items}");
    let required = items["required"].as_array().expect("items required");
    for field in ["hardware", "profile_kind", "policies", "capabilities"] {
        assert!(
            required.iter().any(|r| r == field),
            "items required missing {field}: {items}"
        );
    }
}

#[test]
fn bundle_deserialize_validates_digest_and_paths() {
    // Derived Deserialize accepted forged bundles as forge-issued:
    // tampered file content under the original digest, traversal
    // file paths, and duplicate mesh peers.
    let bundle = generate_fleet_bundle(&preset_just_works()).unwrap();
    let good = serde_json::to_value(&bundle).unwrap();
    assert!(serde_json::from_value::<DeploymentBundle>(good.clone()).is_ok());
    let mut tampered = good.clone();
    tampered["files"]["docs/MANUAL.md"] = json!("forged manual");
    assert!(
        serde_json::from_value::<DeploymentBundle>(tampered).is_err(),
        "tampered bundle deserialized under original digest"
    );
    let mut traversal = good.clone();
    traversal["files"]["../escape.txt"] = json!("x");
    assert!(
        serde_json::from_value::<DeploymentBundle>(traversal).is_err(),
        "traversal path deserialized"
    );
    let mut dup_peer = good;
    dup_peer["mesh_sync_peers"] = json!([["a", "b"], ["a", "b"]]);
    assert!(
        serde_json::from_value::<DeploymentBundle>(dup_peer).is_err(),
        "duplicate mesh peers deserialized"
    );
}
