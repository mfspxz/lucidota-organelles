//! luci2ota-forge as a native organelle (`fg`, row 192): preset /
//! recommend / bundle over the vendored forge, delegating to
//! command::run_op so membrane and wire transports agree.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn contract(op: &str, description: &str) -> Contract {
    // Wave60: schemas were bare {"type":"object"} for every op.
    let input_schema = match op {
        "preset" => json!({"type": "object", "additionalProperties": false, "properties": {}}),
        "recommend" => json!({"type": "object", "additionalProperties": false,
        "required": ["hardware"],
        "properties": {
            "hardware": {"type": "object", "additionalProperties": false,
                "required": ["name", "kind", "ram_mb", "disk_gb", "has_gpu", "always_online", "trusted_host"],
                "properties": {
                    "name": {"type": "string", "minLength": 1, "maxLength": 64, "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]*$"},
                    "kind": {"enum": ["linux_laptop", "constrained_vm", "android_device", "linux_workstation_gpu", "linux_server", "cloudflare_workers_paid"]},
                    "ram_mb": {"type": "integer", "minimum": 0, "maximum": 4294967295u64},
                    "disk_gb": {"type": "integer", "minimum": 0, "maximum": 4294967295u64},
                    "has_gpu": {"type": "boolean"},
                    "always_online": {"type": "boolean"},
                    "trusted_host": {"type": "boolean"}
                }},
            "cloud_peer_present": {"type": "boolean"}
        }}),
        // Wave128: fleet was a bare untyped object.
        _ => json!({"type": "object", "additionalProperties": false,
        "properties": {
            "fleet": {"type": "object", "additionalProperties": false,
                "required": ["fleet_name", "nodes"],
                "properties": {
                    "fleet_name": {"type": "string", "minLength": 1, "maxLength": 128},
                    "nodes": {"type": "array", "minItems": 1, "maxItems": 64,
                              "items": {"type": "object", "additionalProperties": false,
                                "required": ["hardware", "profile_kind", "packaging",
                                  "node_principal", "cas", "event_log", "hot_index",
                                  "vectors", "ner", "wasm_runtime", "working_set_mb",
                                  "cas_cache_gb", "ready_queue_cap",
                                  "enable_operator_chat_ws", "enable_allowlisted_mcp",
                                  "enable_rest_api", "ontology", "enable_provenance_graph",
                                  "enable_workflow_95_5", "enable_lease_broker",
                                  "enable_mutation_gate", "enable_redteam_gate",
                                  "policies", "capabilities", "estimated_ram_mb"],
                                "properties": {
                                  "hardware": {"type": "object"},
                                  "profile_kind": {"type": "string"},
                                  "policies": {"type": "array", "maxItems": 64},
                                  "capabilities": {"type": "array", "maxItems": 64}}}}
                }},
            "full": {"type": "boolean"}
        }}),
    };
    Contract {
        op: op.to_string(),
        description: format!("{description}; strict canonical input handling"),
        input_schema,
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn forge_manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-forge".to_string(),
        codon: "fg".to_string(),
        version: "0.1.0".to_string(),
        description: "deterministic fleet configurator: just-works preset, node recommendation, deployment bundle with dual-recall docs (vendored row192); strict canonical input handling".to_string(),
        contracts: vec![
            contract("preset", "just-works FleetSpec"),
            contract("recommend", "NodeHardware -> NodeDeploymentSpec"),
            contract("bundle", "FleetSpec (or preset) -> DeploymentBundle summary/full"),
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

pub struct ForgeOrg {
    manifest: OrganelleManifest,
}

pub fn forge_organelle() -> Arc<dyn Organelle> {
    Arc::new(ForgeOrg {
        manifest: forge_manifest(),
    })
}

impl Organelle for ForgeOrg {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        // Wave60: unknown op was masked as "failed".
        if !matches!(op, "preset" | "recommend" | "bundle") {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                crate::command::bounded_echo(op)
            )));
        }
        crate::command::run_op(op, &input).map_err(OrganelleError::failed)
    }
}
