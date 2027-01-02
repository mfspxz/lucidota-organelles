//! Deterministic hardware-aware recommender, "Just Works" preset, and System-Zero
//! spine emitter for Linux, Android APK, and Cloudflare Workers Paid.

use crate::model::{
    CapabilityPack, CasBackend, DeploymentBundle, EventLogBackend, FleetSpec, ForgeError,
    HotIndexBackend, NerBackend, NodeDeploymentSpec, NodeHardware, NodeKind, PackagingMode,
    VectorBackend, WasmRuntime,
};
use luci2ota_core::{to_canonical_bytes, ContentDigest, PrincipalKind};
use luci2ota_layer2::{CompiledOntology, OntologyPreset};
use luci2ota_layer3::{AllowlistedMcpTool, DefaultDenyPolicy};
use luci2ota_layer4::compile_manual;
use std::collections::{BTreeMap, BTreeSet};

fn is_invisible(c: char) -> bool {
    // Wave128: extended invisible set.
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Wave128: node names become spine path components; trailing
/// dots, consecutive dots and Windows reserved device names
/// strip/collide on case-insensitive filesystems.
pub(crate) fn node_name_ok(name: &str) -> bool {
    let reserved = matches!(
        name.to_ascii_lowercase().as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    );
    !name.is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.ends_with('.')
        && !name.contains("..")
        && !reserved
}

/// One-click "Just Works" preset for everyday users (zero enthusiast setup needed):
/// single local Linux binary, encrypted local CAS, SQLite WAL + FTS5, Basic10 ontology,
/// strict default-deny agent policy, and Dual-Recall docs.
pub fn preset_just_works() -> FleetSpec {
    let hw = NodeHardware {
        name: "local-primary".into(),
        kind: NodeKind::LinuxLaptop,
        ram_mb: 4096,
        disk_gb: 128,
        has_gpu: false,
        always_online: false,
        trusted_host: true,
    };
    let mut node = recommend_node_profile(&hw, false);
    node.packaging = PackagingMode::SingleBinary;
    node.event_log = EventLogBackend::SqliteWal;
    node.hot_index = HotIndexBackend::SqliteFts5;
    FleetSpec {
        fleet_name: "just-works".into(),
        nodes: vec![node],
    }
}

/// Automatically size all 4 layers for a given node's hardware & trust profile.
pub fn recommend_node_profile(hw: &NodeHardware, cloud_peer_present: bool) -> NodeDeploymentSpec {
    let mut spec = match hw.kind {
        NodeKind::CloudflareWorkersPaid => {
            let mut mcp_policy =
                DefaultDenyPolicy::deny_all("cloud-mcp-client", PrincipalKind::DelegatedAgent);
            mcp_policy.allowlisted_tools = BTreeSet::from([
                AllowlistedMcpTool::DropEvidence,
                AllowlistedMcpTool::LookupEntity,
                AllowlistedMcpTool::WorkflowStatus,
                AllowlistedMcpTool::QueueForOperator,
                AllowlistedMcpTool::VerifyReceipt,
                AllowlistedMcpTool::DocsLookup,
            ]);
            mcp_policy.wasmi_fuel_limit = 500_000;

            NodeDeploymentSpec {
                hardware: hw.clone(),
                profile_kind: "cloudflare-worker".into(),
                packaging: PackagingMode::SideBySideModular,
                node_principal: PrincipalKind::SystemService,
                cas: CasBackend::CloudflareR2Native,
                event_log: EventLogBackend::CloudflareDurableObjectSqlite,
                hot_index: HotIndexBackend::CloudflareDoSqliteFts,
                vectors: VectorBackend::CloudflareVectorizeNative,
                ner: NerBackend::RegexPlusCloudWorkersAi,
                wasm_runtime: WasmRuntime::CloudflareWorkerIsolate,
                working_set_mb: 64,
                cas_cache_gb: 10,
                ready_queue_cap: 256,
                // Wave93: untrusted Cloudflare recommendation
                // enabled operator chat, which generate_fleet_bundle
                // then rejected — recommend produced invalid specs.
                enable_operator_chat_ws: hw.trusted_host,
                enable_allowlisted_mcp: true,
                enable_rest_api: true,
                ontology: OntologyPreset::Basic10,
                enable_provenance_graph: true,
                enable_workflow_95_5: true,
                enable_lease_broker: true,
                enable_mutation_gate: true,
                enable_redteam_gate: true,
                policies: vec![mcp_policy],
                capabilities: vec![
                    CapabilityPack::DeterministicAlgorithms,
                    CapabilityPack::ContradictionAnalysis,
                    CapabilityPack::DualRecallDocForge,
                    CapabilityPack::MultiModelCouncil,
                ],
                estimated_ram_mb: 64,
            }
        }
        NodeKind::AndroidDevice => {
            let working_set_mb = (hw.ram_mb / 32).clamp(16, 128);
            let mut guest_policy =
                DefaultDenyPolicy::deny_all("android-agent-client", PrincipalKind::DelegatedAgent);
            guest_policy.wasmi_fuel_limit = 0;

            NodeDeploymentSpec {
                hardware: hw.clone(),
                profile_kind: "android-apk".into(),
                packaging: PackagingMode::SingleBinary,
                // Wave93: untrusted Android was always Operator
                // principal + operator chat (bundle-invalid).
                node_principal: if hw.trusted_host {
                    PrincipalKind::Operator
                } else {
                    PrincipalKind::DelegatedAgent
                },
                cas: if cloud_peer_present {
                    CasBackend::LocalFsPlusR2S3E2ee
                } else {
                    CasBackend::LocalFsE2ee
                },
                event_log: EventLogBackend::SqliteWal,
                hot_index: HotIndexBackend::SqliteFts5,
                vectors: if cloud_peer_present {
                    VectorBackend::OffloadToCloudVectorize
                } else {
                    VectorBackend::Disabled
                },
                ner: NerBackend::RegexOnly,
                wasm_runtime: WasmRuntime::WasmiFuelMetered,
                working_set_mb,
                cas_cache_gb: (hw.disk_gb / 4).clamp(1, 32),
                ready_queue_cap: 128,
                enable_operator_chat_ws: hw.trusted_host,
                enable_allowlisted_mcp: false,
                enable_rest_api: true,
                ontology: OntologyPreset::Basic10,
                enable_provenance_graph: true,
                enable_workflow_95_5: true,
                enable_lease_broker: true,
                enable_mutation_gate: true,
                enable_redteam_gate: true,
                policies: vec![guest_policy],
                capabilities: vec![
                    CapabilityPack::DeterministicAlgorithms,
                    CapabilityPack::DualRecallDocForge,
                    CapabilityPack::OffGridGisPack,
                ],
                estimated_ram_mb: 48 + working_set_mb,
            }
        }
        NodeKind::ConstrainedVm if !hw.trusted_host => {
            let working_set_mb = (hw.ram_mb / 16).clamp(16, 128);
            let mut vm_policy = DefaultDenyPolicy::deny_all(
                format!("{}-mcp", hw.name),
                PrincipalKind::DelegatedAgent,
            );
            vm_policy
                .readable_partitions
                .insert(format!("{}-partition", hw.name));
            vm_policy.allowlisted_tools = BTreeSet::from([
                AllowlistedMcpTool::DropEvidence,
                AllowlistedMcpTool::SearchPartition,
                AllowlistedMcpTool::LookupEntity,
                AllowlistedMcpTool::WorkflowStatus,
                AllowlistedMcpTool::QueueForOperator,
                AllowlistedMcpTool::VerifyReceipt,
                AllowlistedMcpTool::DocsLookup,
            ]);
            vm_policy.wasmi_fuel_limit = 250_000;

            NodeDeploymentSpec {
                hardware: hw.clone(),
                profile_kind: "linux-node".into(),
                packaging: PackagingMode::SingleBinary,
                node_principal: PrincipalKind::DelegatedAgent,
                cas: if cloud_peer_present {
                    CasBackend::WriteOnlyDropboxR2E2ee
                } else {
                    CasBackend::LocalFsE2ee
                },
                event_log: EventLogBackend::Redb,
                hot_index: HotIndexBackend::RedbPlusTantivy,
                vectors: if cloud_peer_present {
                    VectorBackend::OffloadToCloudVectorize
                } else {
                    VectorBackend::RedbQuantizedI8
                },
                ner: NerBackend::RegexOnly,
                wasm_runtime: WasmRuntime::WasmiFuelMetered,
                working_set_mb,
                cas_cache_gb: (hw.disk_gb / 4).clamp(1, 40),
                ready_queue_cap: 128,
                enable_operator_chat_ws: false,
                enable_allowlisted_mcp: true,
                enable_rest_api: true,
                ontology: OntologyPreset::Basic10,
                enable_provenance_graph: true,
                enable_workflow_95_5: true,
                enable_lease_broker: true,
                enable_mutation_gate: true,
                enable_redteam_gate: true,
                policies: vec![vm_policy],
                capabilities: vec![
                    CapabilityPack::DeterministicAlgorithms,
                    CapabilityPack::DualRecallDocForge,
                ],
                estimated_ram_mb: 48 + working_set_mb,
            }
        }
        _ => {
            let low_ram = hw.ram_mb <= 4096;
            let working_set_mb = if low_ram {
                (hw.ram_mb / 16).clamp(16, 192)
            } else {
                (hw.ram_mb / 8).clamp(128, 2048)
            };
            let ner = if hw.ram_mb >= 8192 {
                NerBackend::RegexPlusLocalGlinerOnnx
            } else if cloud_peer_present {
                NerBackend::RegexPlusCloudWorkersAi
            } else {
                NerBackend::RegexOnly
            };
            let vectors = if hw.ram_mb >= 16384 && hw.kind == NodeKind::LinuxServer {
                VectorBackend::Qdrant
            } else if cloud_peer_present && low_ram {
                VectorBackend::OffloadToCloudVectorize
            } else {
                VectorBackend::RedbQuantizedI8
            };
            let base_overhead = match ner {
                NerBackend::RegexPlusLocalGlinerOnnx => 260,
                _ => 64,
            };
            let mut capabilities = vec![
                CapabilityPack::DeterministicAlgorithms,
                CapabilityPack::CodingChangeGate,
                CapabilityPack::ContradictionAnalysis,
                CapabilityPack::DualRecallDocForge,
            ];
            if hw.ram_mb >= 8192 {
                capabilities.push(CapabilityPack::SandboxedToolSynthesis);
            }
            if hw.has_gpu {
                capabilities.push(CapabilityPack::AudioBriefing);
            }

            NodeDeploymentSpec {
                hardware: hw.clone(),
                profile_kind: "linux-node".into(),
                packaging: if hw.kind == NodeKind::LinuxServer {
                    PackagingMode::SideBySideModular
                } else {
                    PackagingMode::SingleBinary
                },
                node_principal: if hw.trusted_host {
                    PrincipalKind::Operator
                } else {
                    PrincipalKind::DelegatedAgent
                },
                cas: if cloud_peer_present {
                    CasBackend::LocalFsPlusR2S3E2ee
                } else {
                    CasBackend::LocalFsE2ee
                },
                event_log: EventLogBackend::Redb,
                hot_index: HotIndexBackend::RedbPlusTantivy,
                vectors,
                ner,
                wasm_runtime: WasmRuntime::WasmiFuelMetered,
                working_set_mb,
                cas_cache_gb: (hw.disk_gb / 3).clamp(1, 500),
                ready_queue_cap: if low_ram { 128 } else { 512 },
                enable_operator_chat_ws: hw.trusted_host,
                enable_allowlisted_mcp: true,
                enable_rest_api: true,
                ontology: OntologyPreset::Basic10,
                enable_provenance_graph: true,
                enable_workflow_95_5: true,
                enable_lease_broker: true,
                enable_mutation_gate: true,
                enable_redteam_gate: true,
                policies: vec![DefaultDenyPolicy::deny_all(
                    format!("{}-agent", hw.name),
                    PrincipalKind::DelegatedAgent,
                )],
                capabilities,
                estimated_ram_mb: base_overhead + working_set_mb,
            }
        }
    };
    // Wave128: fixed overhead + minimum working set exceeded
    // tiny RAM, so recommend produced bundle-invalid specs.
    // Clamp sizing to the hardware it was recommended for.
    if hw.kind != NodeKind::CloudflareWorkersPaid {
        spec.working_set_mb = spec.working_set_mb.min(hw.ram_mb.max(1));
        spec.estimated_ram_mb = spec.estimated_ram_mb.min(hw.ram_mb);
        spec.cas_cache_gb = spec.cas_cache_gb.min(hw.disk_gb);
    }
    spec
}

/// Validate all 4 layers (OOM safety, trust boundaries, ontology compilation,
/// default-deny policies) and deterministically emit System-Zero deployment spines
/// + unified Human/Machine Recall documentation.
pub fn generate_fleet_bundle(fleet: &FleetSpec) -> Result<DeploymentBundle, ForgeError> {
    if fleet.nodes.is_empty() {
        return Err(ForgeError::EmptyFleet);
    }
    // Wave29: fleet/node names flow into bundle file paths
    // (spines/<name>/...) and manual headings; duplicates silently
    // overwrote each other's spine files. Validate shape, uniqueness,
    // and count before generating anything.
    let invalid = |m: String| ForgeError::Invalid(m);
    if fleet.fleet_name.is_empty()
        || fleet.fleet_name.chars().count() > 128
        || fleet.fleet_name.trim() != fleet.fleet_name
        || fleet
            .fleet_name
            .chars()
            .any(|c| c.is_control() || c == '`' || is_invisible(c))
    {
        return Err(invalid(
            "fleet_name must be 1..=128 chars, unpadded, no controls/backticks/invisibles".into(),
        ));
    }
    // Wave93: every Cloudflare node emits the same spine paths;
    // a second one silently overwrote the first.
    if fleet
        .nodes
        .iter()
        .filter(|n| n.hardware.kind == NodeKind::CloudflareWorkersPaid)
        .count()
        > 1
    {
        return Err(invalid("at most one cloudflare node per fleet".into()));
    }
    if fleet.nodes.len() > 64 {
        return Err(invalid("at most 64 nodes".into()));
    }
    let mut names = std::collections::BTreeSet::new();
    for node in &fleet.nodes {
        let name = &node.hardware.name;
        let shape_ok = node_name_ok(name);
        if !shape_ok {
            return Err(invalid(format!("unsafe node name {name:?}")));
        }
        // Wave93: case-insensitive duplicates overwrite each
        // other's spines on case-insensitive filesystems.
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(invalid(format!("duplicate node name {name:?}")));
        }
        if node.hardware.kind != NodeKind::CloudflareWorkersPaid
            && (node.hardware.ram_mb == 0 || node.hardware.disk_gb == 0)
        {
            return Err(invalid(format!(
                "node {name:?} needs ram_mb>=1 and disk_gb>=1"
            )));
        }
        if node.policies.len() > 64 || node.capabilities.len() > 64 {
            return Err(invalid(format!(
                "node {name:?} policies/capabilities cap 64"
            )));
        }
        // Wave60: resource sizing was unchecked beyond RAM totals —
        // CAS cache larger than its disk, zero/absurd queue caps and
        // zero memory sizing all generated bundles.
        let cloudflare = node.hardware.kind == NodeKind::CloudflareWorkersPaid;
        if !cloudflare && node.cas_cache_gb > node.hardware.disk_gb {
            return Err(invalid(format!(
                "node {name:?} cas_cache_gb exceeds disk_gb"
            )));
        }
        if node.ready_queue_cap == 0 || node.ready_queue_cap > 1_000_000 {
            return Err(invalid(format!(
                "node {name:?} ready_queue_cap must be 1..=1000000"
            )));
        }
        if node.working_set_mb == 0 || node.estimated_ram_mb == 0 {
            return Err(invalid(format!(
                "node {name:?} working_set_mb/estimated_ram_mb must be >= 1"
            )));
        }
        // Wave60: duplicate capabilities / policy subjects were
        // silently carried into the bundle.
        let mut caps = std::collections::BTreeSet::new();
        if node.capabilities.iter().any(|c| !caps.insert(*c)) {
            return Err(invalid(format!("node {name:?} duplicate capability")));
        }
        let mut subjects = std::collections::BTreeSet::new();
        if node
            .policies
            .iter()
            .any(|pol| !subjects.insert(pol.subject.clone()))
        {
            return Err(invalid(format!("node {name:?} duplicate policy subject")));
        }
        // Wave128: padded/invisible policy subjects duplicated
        // canonical subjects as distinct identities.
        if node.policies.iter().any(|pol| {
            pol.subject.is_empty()
                || pol.subject.trim() != pol.subject
                || pol.subject.chars().count() > 256
                || pol
                    .subject
                    .chars()
                    .any(|c| c.is_control() || is_invisible(c))
        }) {
            return Err(invalid(format!(
                "node {name:?} policy subject must be canonical"
            )));
        }
        // Wave128: the manual claims default-deny enforcement on
        // every node; a bundle with gates off / no policies
        // must not generate that claim.
        if !node.enable_mutation_gate || !node.enable_lease_broker || node.policies.is_empty() {
            return Err(invalid(format!(
                "node {name:?} requires mutation gate, lease broker and >=1 policy"
            )));
        }
        // Wave128: backends must be runnable on the node kind
        // (profile_kind alone was checked before).
        let backend_ok = match node.hardware.kind {
            NodeKind::CloudflareWorkersPaid => {
                node.cas == CasBackend::CloudflareR2Native
                    && node.event_log == EventLogBackend::CloudflareDurableObjectSqlite
                    && node.hot_index == HotIndexBackend::CloudflareDoSqliteFts
                    && matches!(
                        node.vectors,
                        VectorBackend::CloudflareVectorizeNative
                            | VectorBackend::OffloadToCloudVectorize
                            | VectorBackend::Disabled
                    )
                    && matches!(
                        node.ner,
                        NerBackend::RegexPlusCloudWorkersAi | NerBackend::RegexOnly
                    )
                    && node.wasm_runtime == WasmRuntime::CloudflareWorkerIsolate
            }
            NodeKind::AndroidDevice => {
                matches!(
                    node.cas,
                    CasBackend::LocalFsE2ee | CasBackend::LocalFsPlusR2S3E2ee
                ) && node.event_log == EventLogBackend::SqliteWal
                    && node.hot_index == HotIndexBackend::SqliteFts5
                    && matches!(
                        node.vectors,
                        VectorBackend::Disabled | VectorBackend::OffloadToCloudVectorize
                    )
                    && node.ner == NerBackend::RegexOnly
                    && node.wasm_runtime == WasmRuntime::WasmiFuelMetered
            }
            _ => {
                matches!(
                    node.cas,
                    CasBackend::LocalFsE2ee
                        | CasBackend::LocalFsPlusR2S3E2ee
                        | CasBackend::WriteOnlyDropboxR2E2ee
                ) && matches!(
                    node.event_log,
                    EventLogBackend::Redb | EventLogBackend::SqliteWal | EventLogBackend::Postgres
                ) && matches!(
                    node.hot_index,
                    HotIndexBackend::RedbPlusTantivy | HotIndexBackend::SqliteFts5
                ) && !matches!(node.vectors, VectorBackend::CloudflareVectorizeNative)
                    && node.wasm_runtime == WasmRuntime::WasmiFuelMetered
            }
        };
        if !backend_ok {
            return Err(invalid(format!(
                "node {name:?} backend does not match node kind"
            )));
        }
        // Wave60: profile_kind was free text flowing into the
        // manifest/manual (newline injection included) and could
        // contradict the node kind whose spine is emitted.
        let expected_profile = match node.hardware.kind {
            NodeKind::CloudflareWorkersPaid => "cloudflare-worker",
            NodeKind::AndroidDevice => "android-apk",
            _ => "linux-node",
        };
        if node.profile_kind != expected_profile {
            return Err(invalid(format!(
                "node {name:?} profile_kind {:?} does not match kind (want {expected_profile})",
                node.profile_kind
            )));
        }
    }

    let mut compiled_ontologies = Vec::with_capacity(fleet.nodes.len());
    for node in &fleet.nodes {
        if !node.hardware.trusted_host
            && (node.node_principal == PrincipalKind::Operator || node.enable_operator_chat_ws)
        {
            return Err(ForgeError::UntrustedHostOperatorKey {
                node: node.hardware.name.clone(),
            });
        }
        if node.hardware.kind != NodeKind::CloudflareWorkersPaid
            && (node.working_set_mb > node.hardware.ram_mb
                || node.estimated_ram_mb > node.hardware.ram_mb)
        {
            return Err(ForgeError::MemoryBudgetExceeded {
                node: node.hardware.name.clone(),
                working_set_mb: node.working_set_mb,
                estimated_ram_mb: node.estimated_ram_mb,
                ram_mb: node.hardware.ram_mb,
            });
        }
        for policy in &node.policies {
            policy.validate()?;
        }
        compiled_ontologies.push(CompiledOntology::compile(&node.ontology)?);
    }

    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut mesh_sync_peers: Vec<(String, String)> = Vec::new();
    let mut all_policies = Vec::new();
    let cloud_hub = fleet
        .nodes
        .iter()
        .find(|n| n.hardware.kind == NodeKind::CloudflareWorkersPaid)
        .map(|n| n.hardware.name.clone());

    let mut manifest_toml = format!(
        "# Deterministic Fleet Manifest — generated by luci2ota-forge\nfleet_name = {:?}\n\n",
        fleet.fleet_name
    );
    let mut manual_md = format!(
        "# 1 Fleet Overview\nFleet `{}` compiled deterministically by `luci2ota-forge`. See → 2 and → 3.\n\n# 2 Nodes\n",
        fleet.fleet_name
    );

    for (idx, node) in fleet.nodes.iter().enumerate() {
        let onto = &compiled_ontologies[idx];
        manifest_toml.push_str(&format!(
            "[[node]]\nname = {:?}\nprofile = {:?}\npackaging = {:?}\nprincipal = {:?}\ncas = {:?}\nevent_log = {:?}\nhot_index = {:?}\nvectors = {:?}\nner = {:?}\nwasm_runtime = {:?}\nontology = {:?}\nworking_set_mb = {}\ncas_cache_gb = {}\nready_queue_cap = {}\n\n",
            node.hardware.name,
            node.profile_kind,
            node.packaging,
            node.node_principal,
            node.cas,
            node.event_log,
            node.hot_index,
            node.vectors,
            node.ner,
            node.wasm_runtime,
            onto.label,
            node.working_set_mb,
            node.cas_cache_gb,
            node.ready_queue_cap,
        ));

        let sec_num = idx + 1;
        manual_md.push_str(&format!(
            "## 2.{sec_num} {}\nProfile: `{}` ({:?}) · Principal: `{:?}` · Ontology: `{}` ({} terms).{}\n\n",
            node.hardware.name,
            node.profile_kind,
            node.packaging,
            node.node_principal,
            onto.label,
            onto.total_terms(),
            onto.public_warning
                .map(|w| format!("\nWARNING: {w}"))
                .unwrap_or_default()
        ));

        match node.hardware.kind {
            NodeKind::CloudflareWorkersPaid => {
                emit_cloudflare_spine(&fleet.fleet_name, &mut files);
            }
            NodeKind::AndroidDevice => {
                emit_android_spine(node, &mut files);
                if let Some(ref hub) = cloud_hub {
                    mesh_sync_peers.push((node.hardware.name.clone(), hub.clone()));
                }
            }
            _ => {
                emit_linux_spine(node, &mut files);
                if let Some(ref hub) = cloud_hub {
                    mesh_sync_peers.push((node.hardware.name.clone(), hub.clone()));
                }
            }
        }

        all_policies.extend(node.policies.iter().cloned());
    }

    manual_md.push_str(
        "# 3 Security Policy\nDefault-deny capability enforcement is active on every node. \
         Delegated agents cannot access Operator signing keys, raw credentials, raw shell, or mutate Cold CAS. See → 1.\n",
    );

    let compiled_manual = compile_manual(
        &format!("luci2ota — {}", fleet.fleet_name),
        "0.1.0",
        &manual_md,
    )?;

    files.insert("luci2ota-fleet.toml".into(), manifest_toml);
    files.insert(
        "policies/default-deny-policies.json".into(),
        serde_json::to_string_pretty(&all_policies).unwrap_or_default(),
    );
    // Unified Dual-Recall Documentation (Human Recall + Machine Recall)
    files.insert("docs/MANUAL.md".into(), manual_md);
    files.insert(
        "docs/human/manual.html".into(),
        compiled_manual.render_human_html(),
    );
    files.insert(
        "docs/machine/llms.txt".into(),
        compiled_manual.render_llms_txt(),
    );
    files.insert(
        "docs/machine/graph.json".into(),
        compiled_manual.render_machine_graph_json(),
    );

    let canonical = to_canonical_bytes(&files).unwrap_or_default();
    let bundle_digest = ContentDigest::hash_domain(b"luci2ota.bundle.v1", &canonical);

    Ok(DeploymentBundle {
        fleet_name: fleet.fleet_name.clone(),
        bundle_digest,
        files,
        mesh_sync_peers,
    })
}

fn emit_linux_spine(node: &NodeDeploymentSpec, files: &mut BTreeMap<String, String>) {
    let prefix = format!("spines/linux/{}", node.hardware.name);
    let build_cmd = match node.packaging {
        PackagingMode::SingleBinary => {
            "cargo build -p luci2ota-bin --release --locked\n# Output: target/release/luci2ota (single static-friendly binary)"
        }
        PackagingMode::SideBySideModular => {
            "cargo build --workspace --release --locked\n# Side-by-side modular binaries launched via systemd template"
        }
    };
    files.insert(
        format!("{prefix}/build.sh"),
        format!("#!/usr/bin/env bash\nset -euo pipefail\n{build_cmd}\n"),
    );
    files.insert(
        format!("{prefix}/luci2ota.service"),
        format!(
            "[Unit]\nDescription=luci2ota System-Zero Node ({name})\nAfter=network-online.target\n\n\
             [Service]\nExecStart=/usr/local/bin/luci2ota serve --data-dir /var/lib/luci2ota --bind 127.0.0.1:8787\n\
             Restart=on-failure\nNoNewPrivileges=yes\nProtectSystem=strict\nProtectHome=yes\nPrivateTmp=yes\n\
             MemoryMax={mem}M\n\n[Install]\nWantedBy=multi-user.target\n",
            name = node.hardware.name,
            mem = node.estimated_ram_mb.saturating_add(64)
        ),
    );
}

fn emit_cloudflare_spine(fleet_name: &str, files: &mut BTreeMap<String, String>) {
    // Wave93: the slug was lowercased fleet_name with spaces
    // dashed — quotes in the name injected arbitrary keys into
    // wrangler.jsonc. Slugify to [a-z0-9-] only.
    let mut slug = String::new();
    for c in fleet_name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    let slug = if slug.is_empty() { "fleet" } else { slug };
    files.insert(
        "spines/cloudflare/wrangler.jsonc".into(),
        format!(
            r#"{{
  "name": "luci2ota-cloud-{slug}",
  "main": "build/worker/shim.mjs",
  "compatibility_date": "2026-10-01",
  "durable_objects": {{
    "bindings": [{{ "name": "USER_INTAKE_DO", "class_name": "UserIntakeDO" }}]
  }},
  "migrations": [{{ "tag": "v1", "new_sqlite_classes": ["UserIntakeDO"] }}],
  "r2_buckets": [{{ "binding": "COLD_CAS_R2", "bucket_name": "luci2ota-cold-cas" }}],
  "queues": {{
    "producers": [{{ "binding": "SLOW_LANE_QUEUE", "queue": "luci2ota-slow-lane" }}]
  }},
  "vectorize": [{{ "binding": "VECTOR_INDEX", "index_name": "luci2ota-vectors" }}],
  "ai": {{ "binding": "AI" }}
}}
"#
        ),
    );
    files.insert(
        "spines/cloudflare/deploy.sh".into(),
        "#!/usr/bin/env bash\nset -euo pipefail\ncargo build --target wasm32-unknown-unknown --release\nnpx wrangler deploy\n"
            .into(),
    );
}

fn emit_android_spine(node: &NodeDeploymentSpec, files: &mut BTreeMap<String, String>) {
    let prefix = format!("spines/android/{}", node.hardware.name);
    files.insert(
        format!("{prefix}/AndroidManifest.xml"),
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.luci2ota.app">
    <uses-permission android:name="android.permission.INTERNET" />
    <application android:label="luci2ota" android:allowBackup="false">
        <activity android:name=".MainActivity" android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#
        .into(),
    );
    files.insert(
        format!("{prefix}/build.gradle.kts"),
        r#"plugins { id("com.android.application") }
android {
    namespace = "dev.luci2ota.app"
    compileSdk = 35
    defaultConfig {
        applicationId = "dev.luci2ota.app"
        minSdk = 28
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a") }
    }
}
"#
        .into(),
    );
    files.insert(
        format!("{prefix}/build-apk.sh"),
        "#!/usr/bin/env bash\nset -euo pipefail\n# Requires Android NDK + cargo-ndk:\ncargo ndk -t arm64-v8a -o app/src/main/jniLibs build -p luci2ota-core --release\n./gradlew assembleRelease\n"
            .into(),
    );
}
