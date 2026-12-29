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
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: json!({"type": "object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn forge_manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-forge".to_string(),
        codon: "fg".to_string(),
        version: "0.1.0".to_string(),
        description: "deterministic fleet configurator: just-works preset, node recommendation, deployment bundle with dual-recall docs (vendored row192)".to_string(),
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
        crate::command::run_op(op, &input).map_err(OrganelleError::failed)
    }
}
