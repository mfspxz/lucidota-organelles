//! Adversarial security, determinism, and `proptest!` suite for `luci2ota-forge`.

use crate::{
    generate_fleet_bundle, preset_just_works, recommend_node_profile, CasBackend, FleetSpec,
    ForgeError, HotIndexBackend, NodeHardware, NodeKind, PackagingMode, VectorBackend,
};
use luci2ota_core::PrincipalKind;
use luci2ota_layer2::{NvidiaAutoOntologyConfig, OntologyPreset, RingExtensionSource};
use luci2ota_layer3::DefaultDenyPolicy;
use proptest::prelude::*;

#[test]
fn just_works_preset_is_deterministic_and_emits_dual_recall_docs() {
    let fleet = preset_just_works();
    let b1 = generate_fleet_bundle(&fleet).unwrap();
    let b2 = generate_fleet_bundle(&fleet).unwrap();
    assert_eq!(b1.bundle_digest, b2.bundle_digest);
    assert_eq!(b1.files, b2.files);
    assert!(b1.files.contains_key("docs/human/manual.html"));
    assert!(b1.files.contains_key("docs/machine/llms.txt"));
    assert!(b1.files.contains_key("docs/machine/graph.json"));
    assert!(b1
        .files
        .contains_key("spines/linux/local-primary/luci2ota.service"));
}

#[test]
fn tri_platform_fleet_emits_linux_android_cloudflare_spines_and_go50_warning() {
    let cf = recommend_node_profile(
        &NodeHardware {
            name: "cf-edge".into(),
            kind: NodeKind::CloudflareWorkersPaid,
            ram_mb: 128,
            disk_gb: 10,
            has_gpu: false,
            always_online: true,
            trusted_host: true,
        },
        true,
    );
    let mut vm = recommend_node_profile(
        &NodeHardware {
            name: "agent-vm".into(),
            kind: NodeKind::ConstrainedVm,
            ram_mb: 2048,
            disk_gb: 160,
            has_gpu: false,
            always_online: true,
            trusted_host: false,
        },
        true,
    );
    vm.ontology = OntologyPreset::Go50 {
        d25: RingExtensionSource::NvidiaAutoOntology(NvidiaAutoOntologyConfig {
            catalog_name: "domain-ops".into(),
            certified_only: true,
            imported_terms: vec!["DISPATCH".into()],
        }),
        c25: RingExtensionSource::None,
    };
    let phone = recommend_node_profile(
        &NodeHardware {
            name: "pixel-9".into(),
            kind: NodeKind::AndroidDevice,
            ram_mb: 8192,
            disk_gb: 128,
            has_gpu: false,
            always_online: false,
            trusted_host: true,
        },
        true,
    );

    assert_eq!(vm.node_principal, PrincipalKind::DelegatedAgent);
    assert_eq!(vm.cas, CasBackend::WriteOnlyDropboxR2E2ee);
    assert_eq!(vm.hot_index, HotIndexBackend::RedbPlusTantivy);
    assert_eq!(vm.vectors, VectorBackend::OffloadToCloudVectorize);
    assert_eq!(phone.packaging, PackagingMode::SingleBinary);

    let bundle = generate_fleet_bundle(&FleetSpec {
        fleet_name: "tri-spine".into(),
        nodes: vec![cf, vm, phone],
    })
    .unwrap();

    assert!(bundle
        .files
        .contains_key("spines/cloudflare/wrangler.jsonc"));
    assert!(bundle.files.contains_key("spines/linux/agent-vm/build.sh"));
    assert!(bundle
        .files
        .contains_key("spines/android/pixel-9/AndroidManifest.xml"));
    assert!(bundle.files["docs/MANUAL.md"].contains("EXPERIMENTAL PERSONAL ONTOLOGY"));
}

#[test]
fn untrusted_host_cannot_receive_operator_key_or_bypass_default_deny() {
    let mut vm = recommend_node_profile(
        &NodeHardware {
            name: "untrusted-vm".into(),
            kind: NodeKind::ConstrainedVm,
            ram_mb: 2048,
            disk_gb: 160,
            has_gpu: false,
            always_online: true,
            trusted_host: false,
        },
        false,
    );
    vm.node_principal = PrincipalKind::Operator;
    assert!(matches!(
        generate_fleet_bundle(&FleetSpec {
            fleet_name: "bad".into(),
            nodes: vec![vm],
        }),
        Err(ForgeError::UntrustedHostOperatorKey { .. })
    ));

    let bad_policy = DefaultDenyPolicy {
        allow_raw_credentials: true,
        ..Default::default()
    };
    let mut ok_node = preset_just_works().nodes.remove(0);
    ok_node.policies.push(bad_policy);
    assert!(matches!(
        generate_fleet_bundle(&FleetSpec {
            fleet_name: "bad-policy".into(),
            nodes: vec![ok_node],
        }),
        Err(ForgeError::Policy(_))
    ));
}

proptest! {
    #[test]
    fn prop_recommender_always_oom_safe_and_deterministic(
        ram_mb in 512u32..131_072,
        disk_gb in 8u32..4000,
        has_gpu in any::<bool>(),
        trusted_host in any::<bool>(),
        cloud_peer in any::<bool>(),
    ) {
        let kind = if !trusted_host && ram_mb <= 4096 {
            NodeKind::ConstrainedVm
        } else if has_gpu {
            NodeKind::LinuxWorkstationGpu
        } else {
            NodeKind::LinuxLaptop
        };
        let node = recommend_node_profile(&NodeHardware {
            name: "node-prop".into(),
            kind,
            ram_mb,
            disk_gb,
            has_gpu,
            always_online: true,
            trusted_host,
        }, cloud_peer);

        prop_assert!(node.working_set_mb <= ram_mb);
        prop_assert!(node.estimated_ram_mb <= ram_mb);
        let fleet = FleetSpec { fleet_name: "prop".into(), nodes: vec![node] };
        let b1 = generate_fleet_bundle(&fleet).unwrap();
        let b2 = generate_fleet_bundle(&fleet).unwrap();
        prop_assert_eq!(b1.bundle_digest, b2.bundle_digest);
    }
}
