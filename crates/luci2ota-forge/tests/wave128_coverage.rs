// Wave128: luci2ota-forge 23 -> 29. Composition: 1 guard + 5 defect.
use luci2ota_forge::command::{dispatch_line, run_op};
use luci2ota_forge::model::{
    CasBackend, EventLogBackend, FleetSpec, HotIndexBackend, NerBackend, NodeHardware, NodeKind,
    VectorBackend, WasmRuntime,
};
use luci2ota_forge::{
    forge_manifest, generate_fleet_bundle, preset_just_works, recommend_node_profile,
};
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

fn fleet_with(node: luci2ota_forge::NodeDeploymentSpec) -> FleetSpec {
    FleetSpec {
        fleet_name: "fleet".into(),
        nodes: vec![node],
    }
}

#[test]
fn guard_valid_semantics_preserved() {
    let preset = preset_just_works();
    let b1 = generate_fleet_bundle(&preset).unwrap();
    let b2 = generate_fleet_bundle(&preset).unwrap();
    assert_eq!(b1.bundle_digest, b2.bundle_digest);
    assert_eq!(b1.files, b2.files);
    let node = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    assert!(node.estimated_ram_mb <= 4096);
    assert!(generate_fleet_bundle(&fleet_with(node)).is_ok());
}

#[test]
fn recommend_tiny_hardware_bundle_valid() {
    // Recommend clamped working set to >=16MiB and added fixed
    // overhead, so tiny-RAM specs exceeded their own RAM and
    // generate_fleet_bundle rejected recommend's own output.
    for kind in [
        NodeKind::LinuxLaptop,
        NodeKind::LinuxServer,
        NodeKind::AndroidDevice,
        NodeKind::ConstrainedVm,
    ] {
        for trusted in [true, false] {
            for ram_mb in [8u32, 16, 32, 64, 128, 512] {
                let mut h = hw("tiny", kind);
                h.ram_mb = ram_mb;
                h.disk_gb = 1;
                h.trusted_host = trusted;
                let node = recommend_node_profile(&h, false);
                assert!(
                    node.working_set_mb <= ram_mb && node.estimated_ram_mb <= ram_mb,
                    "{kind:?} trusted={trusted} ram={ram_mb}: working={} est={}",
                    node.working_set_mb,
                    node.estimated_ram_mb
                );
                assert!(
                    node.cas_cache_gb <= 1,
                    "{kind:?} cas cache {} exceeds 1GiB disk",
                    node.cas_cache_gb
                );
                generate_fleet_bundle(&fleet_with(node)).unwrap_or_else(|e| {
                    panic!("{kind:?} trusted={trusted} ram={ram_mb} bundle: {e}")
                });
            }
        }
    }
}

#[test]
fn backend_kind_mismatches_rejected() {
    // profile_kind was checked against kind, but the backends
    // were not: a Linux node could declare Cloudflare-only CAS /
    // event-log / isolate runtime and bundle cleanly.
    let linux = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    for mutate in 0..4 {
        let mut node = linux.clone();
        match mutate {
            0 => node.cas = CasBackend::CloudflareR2Native,
            1 => node.event_log = EventLogBackend::CloudflareDurableObjectSqlite,
            2 => node.hot_index = HotIndexBackend::CloudflareDoSqliteFts,
            _ => node.wasm_runtime = WasmRuntime::CloudflareWorkerIsolate,
        }
        assert!(
            generate_fleet_bundle(&fleet_with(node)).is_err(),
            "linux backend mismatch {mutate} bundled"
        );
    }
    let cloud = recommend_node_profile(&hw("cf", NodeKind::CloudflareWorkersPaid), false);
    for mutate in 0..4 {
        let mut node = cloud.clone();
        match mutate {
            0 => node.cas = CasBackend::LocalFsE2ee,
            1 => node.event_log = EventLogBackend::Redb,
            2 => node.vectors = VectorBackend::Qdrant,
            _ => node.wasm_runtime = WasmRuntime::WasmiFuelMetered,
        }
        assert!(
            generate_fleet_bundle(&fleet_with(node)).is_err(),
            "cloudflare backend mismatch {mutate} bundled"
        );
    }
    let mut android = recommend_node_profile(&hw("phone", NodeKind::AndroidDevice), false);
    android.ner = NerBackend::RegexPlusLocalGlinerOnnx;
    assert!(generate_fleet_bundle(&fleet_with(android)).is_err());
}

#[test]
fn security_gates_and_policies_required() {
    // A bundle could disable the mutation/lease gates and carry
    // zero policies while its manual claimed default-deny
    // enforcement was active on every node.
    let base = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    let mut node = base.clone();
    node.enable_mutation_gate = false;
    assert!(
        generate_fleet_bundle(&fleet_with(node)).is_err(),
        "mutation gate off bundled"
    );
    let mut node = base.clone();
    node.enable_lease_broker = false;
    assert!(
        generate_fleet_bundle(&fleet_with(node)).is_err(),
        "lease broker off bundled"
    );
    let mut node = base;
    node.policies.clear();
    assert!(
        generate_fleet_bundle(&fleet_with(node)).is_err(),
        "zero policies bundled"
    );
}

#[test]
fn extended_invisible_and_unsafe_names_rejected() {
    // Extended invisibles in fleet_name; trailing-dot,
    // consecutive-dot and reserved device node names (spine
    // paths collide/strip on Windows filesystems); padded
    // policy subjects duplicating a canonical subject.
    let node = recommend_node_profile(&hw("node-a", NodeKind::LinuxLaptop), false);
    for fleet_name in ["fleet\u{fe0f}", "fleet\u{3164}", "fleet\u{2800}"] {
        let fleet = FleetSpec {
            fleet_name: fleet_name.into(),
            nodes: vec![node.clone()],
        };
        assert!(
            generate_fleet_bundle(&fleet).is_err(),
            "fleet name {fleet_name:?} accepted"
        );
    }
    for name in ["node-a.", "node..a", "con", "AUX", "com1"] {
        let mut n = node.clone();
        n.hardware.name = name.into();
        assert!(
            generate_fleet_bundle(&fleet_with(n)).is_err(),
            "node name {name:?} accepted"
        );
        let out = run_op(
            "recommend",
            &json!({"hardware": {
                "name": name, "kind": "linux_laptop", "ram_mb": 4096,
                "disk_gb": 128, "has_gpu": false, "always_online": false,
                "trusted_host": true
            }}),
        );
        assert!(out.is_err(), "recommend accepted node name {name:?}");
    }
    let mut n = node;
    let mut second = n.policies[0].clone();
    second.subject = format!("{} ", second.subject);
    n.policies.push(second);
    assert!(
        generate_fleet_bundle(&fleet_with(n)).is_err(),
        "padded duplicate policy subject bundled"
    );
}

#[test]
fn manifest_bundle_schema_typed_and_echoes_sanitized() {
    // The bundle op's fleet schema was a bare untyped object;
    // unknown-op echoes kept extended invisibles verbatim.
    let m = forge_manifest();
    let bundle = m.contracts.iter().find(|c| c.op == "bundle").unwrap();
    let fleet_schema = &bundle.input_schema["properties"]["fleet"];
    assert_eq!(
        fleet_schema["additionalProperties"],
        json!(false),
        "fleet schema open"
    );
    assert!(fleet_schema["properties"]["fleet_name"].is_object());
    assert!(fleet_schema["properties"]["nodes"].is_object());
    let out = dispatch_line("{\"op\":\"preset\\u{fe0f}\\u{3164}\",\"input\":{}}");
    let error = out["error"].as_str().unwrap_or_default();
    assert!(
        !error.contains('\u{fe0f}') && !error.contains('\u{3164}'),
        "echo leaked invisibles: {error}"
    );
}
