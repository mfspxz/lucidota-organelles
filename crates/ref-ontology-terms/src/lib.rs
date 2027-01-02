//! Reference organelle: ontology-terms (codon `ot`).
//!
//! The GO-50 shared vocabulary of the PALANTOUR federation, harvested
//! BY COPY from the go-ontology treatment app
//! (`~/workspace/full-send/projects/go-ontology/app/src/lib.rs`,
//! byte-identical, kept as `ontology.rs`): the 50 core terms (RECEIPT,
//! LEDGER, CAS, ORACLE, …), each with a definition, one of 8
//! `TermType`s, a parent hierarchy and a default ternary valence —
//! plus [`TernaryValence`], the canonical -1/0/+1 type the family's
//! scattered valence enums converge on (pt-oracle's gate already does
//! `pub use go_ontology::TernaryValence as Valence;`).
//!
//! Pure API: [`InMemoryOntology::bootstrap_core`] for the GO-50 set,
//! [`InMemoryOntology::load_from_json`] for a caller-supplied set,
//! and the [`OntologyStore`] trait (`resolve`, `by_type`, `children`,
//! `is_a`, `all_terms`).
//!
//! Everything below the re-exports is organelle glue (manifest +
//! trait surface), written for this crate; it is not harvested code.

mod ontology;

pub use ontology::{InMemoryOntology, OntologyStore, OntologyTerm, TermType, TernaryValence};

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use super::{InMemoryOntology, OntologyStore};
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde_json::Value;
    use std::sync::Arc;

    fn contract(op: &str, description: &str, required: &[&str]) -> Contract {
        let props: serde_json::Map<String, Value> = required
            .iter()
            .map(|k| {
                (
                    k.to_string(),
                    serde_json::json!({"type": "string", "minLength": 1, "maxLength": 256, "description": "canonical term identity: 1..=256 chars, unpadded, no control/format/invisible chars"}),
                )
            })
            .collect();
        Contract {
            op: op.to_string(),
            description: description.to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "required": required,
                "additionalProperties": false,
                "properties": props
            }),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }
    }

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "ontology-terms".to_string(),
            codon: "ot".to_string(),
            version: "1.0.0".to_string(),
            description: "GO-50 ontology term store + canonical TernaryValence; strict invisible/missing-null-mistyped handling".to_string(),
            contracts: vec![
                contract("resolve", "resolve one GO-50 term by name; strict invisible/missing-null-mistyped handling", &["term"]),
                contract(
                    "is_a",
                    "transitive is-a check in the term hierarchy; strict invisible/missing-null-mistyped handling",
                    &["child", "parent"],
                ),
                contract(
                    "count",
                    "number of terms in the bootstrapped GO-50 store; strict invisible/missing-null-mistyped handling",
                    &[],
                ),
            ],
            authority: Authority {
                mutation_class: MutationClass::ReadOnly,
                declared_valence: Valence::Candidate, // legacy bootstrap set, not the GO-50 lock (wave92)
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

    pub struct OntologyTerms {
        manifest: OrganelleManifest,
        store: InMemoryOntology,
    }

    pub fn organelle() -> Arc<dyn Organelle> {
        Arc::new(OntologyTerms {
            manifest: manifest(),
            store: InMemoryOntology::bootstrap_core(),
        })
    }

    impl Organelle for OntologyTerms {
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
            // Wave92: mistyped/missing fields silently became "" ->
            // null/false; unknown fields ignored; op echo unbounded.
            fn bounded(s: &str) -> String {
                let mut out: String = s
                    .chars()
                    .take(64)
                    .map(|c| {
                        if c.is_control() || super::ontology::identity_format_char(c) {
                            '?'
                        } else {
                            c
                        }
                    })
                    .collect();
                if s.chars().count() > 64 {
                    out.push('…');
                }
                out
            }
            /// Wave162: JSON shape name for missing/null/mistyped distinction.
            fn shape(v: &Value) -> &'static str {
                match v {
                    Value::Null => "null",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Array(_) => "array",
                    Value::Object(_) => "object",
                }
            }
            let allowed: &[&str] = match op {
                "resolve" => &["term"],
                "is_a" => &["child", "parent"],
                "count" => &[],
                _ => {
                    return Err(OrganelleError::not_found(format!(
                        "unknown op {}",
                        bounded(op)
                    )))
                }
            };
            let obj = input.as_object().ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!("input must be object, got {}", shape(&input)),
                )
            })?;
            for (k, v) in obj {
                if !allowed.contains(&k.as_str()) {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
                    ));
                }
            }
            let s = |k: &str| -> Result<String, OrganelleError> {
                // Wave126: missing/mistyped/empty/oversize distinct;
                // extended invisibles are non-canonical identities.
                let v = match input.get(k) {
                    None => {
                        return Err(OrganelleError::new("rejected", format!("{k} missing")));
                    }
                    Some(v) => v.as_str().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!("{k} must be a string, got {}", shape(v)),
                        )
                    })?,
                };
                if v.is_empty() {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("{k} must not be empty"),
                    ));
                }
                if v.chars().count() > 256 {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("{k} exceeds 256 chars"),
                    ));
                }
                if v.trim() != v
                    || v.chars()
                        .any(|c| c.is_control() || super::ontology::identity_format_char(c))
                {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("{k} must be canonical, 1..=256 chars"),
                    ));
                }
                Ok(v.to_string())
            };
            match op {
                "resolve" => match self.store.resolve(&s("term")?) {
                    Some(term) => Ok(serde_json::to_value(term)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?),
                    None => Ok(Value::Null),
                },
                "is_a" => Ok(serde_json::json!({
                    "is_a": self.store.is_a(&s("child")?, &s("parent")?)
                })),
                _ => Ok(serde_json::json!({
                    "terms": self.store.all_terms().len()
                })),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_loads_50_terms() {
        let store = InMemoryOntology::bootstrap_core();
        assert_eq!(store.all_terms().len(), 50);
    }

    #[test]
    fn tripartoken_is_a_term_not_code() {
        // The ontology records the concept in the vocabulary; the
        // three-lane tokenization itself is doc/data only.
        let store = InMemoryOntology::bootstrap_core();
        let t = store.resolve("TRIPARTOKEN").expect("term exists");
        assert!(t.definition.contains("three-lane tokenization system"));
    }
}
