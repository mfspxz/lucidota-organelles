//! `sl` slop-scan organelle (Q6 disposition): ref-slop-scan was a
//! library + CLI bin with zero revdeps, outside the production
//! closure. The scan op now registers in Full36 behind the host
//! membrane (grant + receipt); the CLI bin remains for file-based
//! operator use (exit-code gate), same scanner underneath.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "slop-scan".to_string(),
        codon: "sl".to_string(),
        version: "1.0.0".to_string(),
        description: "anti-AI-slop text scanner: score 0-30, band, findings (Q6 registration)"
            .to_string(),
        contracts: vec![Contract {
            op: "scan".to_string(),
            description: "scan text for AI-slop tells -> score/band/findings".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"],
            }),
            mutation_class: None,
            required_capability: None,
        }],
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

pub struct SlopOrganelle {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(SlopOrganelle {
        manifest: manifest(),
    })
}

impl Organelle for SlopOrganelle {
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
        match op {
            "scan" => {
                let text = input
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| OrganelleError::failed("missing text".to_string()))?;
                let report = ref_slop_scan::scan(text);
                serde_json::from_str(&report.to_json())
                    .map_err(|e| OrganelleError::failed(format!("scan report json: {e}")))
            }
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    #[test]
    fn scan_through_host_with_receipt() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("sl-test", vec![]);
        let clean = h
            .call(
                &ctx,
                "sl",
                "scan",
                serde_json::json!({"text": "The cat sat. It was warm."}),
            )
            .unwrap();
        assert!(clean.output["score"].as_u64().unwrap() <= 30);
        assert!(clean.output["band"].is_string());
        assert!(!clean.receipt_id.is_empty());
    }
}
