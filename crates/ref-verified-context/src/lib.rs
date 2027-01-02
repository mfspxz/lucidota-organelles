//! Reference organelle: verified-context (codon `vc`).
//!
//! The pt-compose wiring, harvested BY COPY from
//! `~/workspace/full-send/projects/pt-crypto-infra/app/pt-compose/src/lib.rs`
//! (originally byte-identical as `compose.rs`; wave57 hardened its
//! input validation, so it is no longer byte-identical). It closes two gaps the
//! recovered pt crypto-infrastructure trio left open:
//!
//! 1. **Signed gate verdicts** — pt-forged's `GateVerdict` provenance
//!    was documentary only. [`sign_verdict`] signs the canonically
//!    serialized verdict with a pt-keystore role key;
//!    [`verify_signed_verdict`] re-checks the Ed25519 signature over
//!    the exact bytes before parsing the verdict back out. Tampering
//!    fails at verification, not at some later consumer.
//! 2. **Earned execution contexts** — pt-contracts' VM trusts
//!    `ExecutionContext.kernel_signature_valid`, a bool the caller
//!    used to merely assert. [`verified_context`] sets it from a real
//!    Ed25519 verification of the kernel signature against a
//!    keystore-held pubkey. A wrong signature honestly yields `false`
//!    and the VM refuses signature-gated scripts.
//!
//! Everything below the re-exports is organelle glue (manifest +
//! trait surface), written for this crate; it is not harvested code.

mod compose;

// Legacy sign/verify re-exported under #[deprecated] (Q10 audit:
// zero production consumers); allow here so the crate itself is
// warning-clean while downstream callers get the deprecation.
#[allow(deprecated)]
pub use compose::{
    sign_verdict, sign_verdict_bound, verified_context, verify_signed_verdict,
    verify_signed_verdict_bound, verify_signed_verdict_bound_pinned, ComposeError,
    HostVerdictTrust, SignedVerdict, SignedVerdictBound, VerdictBinding, BOUND_DOMAIN,
};

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde_json::Value;
    use std::sync::Arc;

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "verified-context".to_string(),
            codon: "vc".to_string(),
            version: "1.0.0".to_string(),
            description:
                "signed gate verdicts + signature-earned execution contexts (pt-compose harvest); strict input, extended-invisible echoes masked, missing/null/mistyped named"
                    .to_string(),
            contracts: vec![Contract {
                op: "verify_signed_verdict_bound".to_string(),
                description:
                    "verify a SignedVerdictBound against the HOST-enrolled trust store                      (pinned role/pubkey, expected binding, host clock — constructor-injected                      via organelle_with_trust, never caller input); legacy unbound verdicts                      and caller-supplied trust fields are refused here"
                        .to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "required": ["signed_verdict"],
                    "additionalProperties": false,
                    "properties": {
                        "signed_verdict": {
                            "type": "object",
                            "additionalProperties": false,
                            "properties": {
                                "binding": {
                                    "type": "object", "additionalProperties": false,
                                    "properties": {
                                        "purpose": {"type": "string", "minLength": 1, "maxLength": 256},
                                        "epoch": {"type": "integer", "minimum": 0},
                                        "issued_at": {"type": "integer", "minimum": 0},
                                        "expires_at": {"type": "integer", "minimum": 0},
                                        "caller": {"type": "string", "minLength": 1, "maxLength": 256},
                                        "operation": {"type": "string", "minLength": 1, "maxLength": 256},
                                        "state_digest": {"type": "string", "minLength": 64, "maxLength": 64}
                                    }
                                },
                                "verdict_json": {"type": "string", "minLength": 1, "maxLength": 1000000},
                                "signer_role": {"enum": ["Master", "Personal", "Void"]},
                                "signer_pubkey": {"type": "string", "minLength": 64, "maxLength": 64},
                                "signature": {"type": "string", "minLength": 128, "maxLength": 128}
                            }
                        }
                    }
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            }],
            authority: Authority {
                mutation_class: MutationClass::ReadOnly,
                declared_valence: Valence::Proven,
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

    fn bounded_echo(s: &str) -> String {
        let mut out: String = s
            .chars()
            .take(64)
            .map(|c| {
                if c.is_control()
                    || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                {
                    '?'
                } else {
                    c
                }
            })
            .collect();
        if s.chars().count() > 64 {
            out.push('\u{2026}');
        }
        out
    }

    pub struct VerifiedContext {
        manifest: OrganelleManifest,
        /// Host-enrolled trust store. `None` = fail-closed shell:
        /// every verification refuses until the host injects trust
        /// by construction (estate pattern: capability arrives by
        /// construction, never by op input).
        trust: Option<super::HostVerdictTrust>,
    }

    /// Fail-closed shell: no trust store enrolled, so
    /// `verify_signed_verdict_bound` refuses everything. A host that
    /// wants real verification wires [`organelle_with_trust`].
    pub fn organelle() -> Arc<dyn Organelle> {
        Arc::new(VerifiedContext {
            manifest: manifest(),
            trust: None,
        })
    }

    /// Host-wired form: pinned role/pubkey, expected binding and
    /// clock come from the host's trust store, not caller input.
    pub fn organelle_with_trust(trust: super::HostVerdictTrust) -> Arc<dyn Organelle> {
        Arc::new(VerifiedContext {
            manifest: manifest(),
            trust: Some(trust),
        })
    }

    impl Organelle for VerifiedContext {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }

        fn handle(
            &self,
            ctx: &CallContext,
            _host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            match op {
                "verify_signed_verdict_bound" => {
                    // Op boundary (Wave 4 row 30): trust parameters
                    // are host config, never caller input. A caller
                    // supplying any of them is attempting to self-pin
                    // / rebind / time-travel — refuse loudly rather
                    // than silently ignoring.
                    for field in ["expected_binding", "now", "pinned_role", "pinned_pubkey"] {
                        if input.get(field).is_some() {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!(
                                    "{field} is host trust config, not caller input; \
                                     pin/binding/clock come from the host trust store"
                                ),
                            ));
                        }
                    }
                    // Wave57: any other unknown field is refused too
                    // (schema is additionalProperties:false; direct
                    // handle must not silently ignore caller input).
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
                    if let Some(obj) = input.as_object() {
                        for (k, v) in obj {
                            if k != "signed_verdict" {
                                return Err(OrganelleError::new(
                                    "rejected",
                                    format!(
                                        "unknown field {:?} (got {})",
                                        bounded_echo(k),
                                        shape(v)
                                    ),
                                ));
                            }
                        }
                    } else {
                        return Err(OrganelleError::new(
                            "rejected",
                            format!("input must be an object, got {}", shape(&input)),
                        ));
                    }
                    // Wave159: missing/null/mistyped signed_verdict
                    // were conflated (missing read as null) and hidden
                    // behind the no-trust error.
                    match input.get("signed_verdict") {
                        None => {
                            return Err(OrganelleError::new(
                                "rejected",
                                "signed_verdict missing (required)",
                            ))
                        }
                        Some(v) if !v.is_object() => {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("signed_verdict must be an object, got {}", shape(v)),
                            ))
                        }
                        _ => {}
                    }
                    let trust = self.trust.as_ref().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            "no host trust store enrolled (organelle_with_trust); \
                             verification fails closed",
                        )
                    })?;
                    // The binding's caller is checked against the
                    // host-bound CallContext identity, not anything
                    // inside the packet or input.
                    if ctx.caller != trust.expected_binding().caller {
                        return Ok(serde_json::json!({
                            "valid": false,
                            "error": "caller does not match host-enrolled binding caller"
                        }));
                    }
                    // Wave89: packet budgeted before whole-value
                    // clone/deserialize; deserialize echoes bounded.
                    {
                        let pkt = &input["signed_verdict"];
                        let mut nodes = 0usize;
                        let mut string_bytes = 0usize;
                        let mut stack: Vec<(&Value, usize)> = vec![(pkt, 0)];
                        while let Some((cur, depth)) = stack.pop() {
                            nodes += 1;
                            if nodes > 10_000 || depth > 32 {
                                return Err(OrganelleError::new(
                                    "rejected",
                                    "signed_verdict exceeds budget (10000 nodes / depth 32)",
                                ));
                            }
                            match cur {
                                Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
                                Value::Object(m) => {
                                    for (k, x) in m {
                                        string_bytes += k.len();
                                        stack.push((x, depth + 1));
                                    }
                                }
                                Value::String(s) => string_bytes += s.len(),
                                _ => {}
                            }
                            if string_bytes > 1_100_000 {
                                return Err(OrganelleError::new(
                                    "rejected",
                                    "signed_verdict exceeds budget (1100000 string bytes)",
                                ));
                            }
                        }
                    }
                    let sv: super::SignedVerdictBound =
                        serde_json::from_value(input["signed_verdict"].clone()).map_err(|e| {
                            OrganelleError::new("rejected", bounded_echo(&e.to_string()))
                        })?;
                    match trust.verify(&sv) {
                        Ok(verdict) => Ok(serde_json::json!({
                            "valid": true,
                            "verdict": serde_json::to_value(&verdict)
                                .map_err(|e| OrganelleError::failed(e.to_string()))?
                        })),
                        Err(e) => Ok(serde_json::json!({
                            "valid": false,
                            "error": bounded_echo(&e.to_string())
                        })),
                    }
                }
                _ => Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded_echo(op)
                ))),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use pt_keystore::{KdfParams, KeyRole, Keystore};
        use std::path::PathBuf;

        struct NoHost;
        impl HostRef for NoHost {
            fn call_organelle(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                _: Value,
            ) -> Result<Value, OrganelleError> {
                Err(OrganelleError::failed("no host"))
            }
            fn approve_write_path(&self, _: &str) -> Result<PathBuf, OrganelleError> {
                Err(OrganelleError::failed("no host"))
            }
            fn approve_egress(&self, _: &str) -> Result<(), OrganelleError> {
                Err(OrganelleError::failed("no host"))
            }
        }

        fn fast_ks() -> Keystore {
            Keystore::create_with_params(
                "row30-test",
                KdfParams {
                    m_cost_kib: 4096,
                    t_cost: 1,
                    p_cost: 1,
                },
            )
            .unwrap()
        }
        fn binding() -> super::super::VerdictBinding {
            super::super::VerdictBinding {
                purpose: "release-gate".into(),
                epoch: 7,
                issued_at: 1_000,
                expires_at: 2_000,
                caller: "dispatcher".into(),
                operation: "promote".into(),
                state_digest: "ab".repeat(32),
            }
        }
        fn host_clock() -> u64 {
            1_500
        }
        fn call(
            org: &Arc<dyn Organelle>,
            caller: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            org.handle(
                &CallContext::new(caller, vec![]),
                &NoHost,
                "verify_signed_verdict_bound",
                input,
            )
        }

        #[test]
        fn row30_op_boundary_host_trust_only() {
            let legit = fast_ks();
            let attacker = fast_ks();
            let verdict = pt_forged::gate(
                "golden path regression gate passes on the proof kernel",
                "VERIFIED",
                true,
            );
            let real =
                super::super::sign_verdict_bound(&legit, KeyRole::Master, binding(), &verdict)
                    .unwrap();
            let forged =
                super::super::sign_verdict_bound(&attacker, KeyRole::Master, binding(), &verdict)
                    .unwrap();

            // Host enrolls legit pin/binding/clock by construction.
            let trust = super::super::HostVerdictTrust::with_clock(
                KeyRole::Master,
                real.signer_pubkey.clone(),
                binding(),
                host_clock,
            )
            .unwrap();
            let org = organelle_with_trust(trust);
            let pkt = |sv: &super::super::SignedVerdictBound| {
                serde_json::json!({
                "signed_verdict": serde_json::to_value(sv).unwrap() })
            };

            // Legit packet, packet-only input: valid.
            let out = call(&org, "dispatcher", pkt(&real)).unwrap();
            assert_eq!(out["valid"], serde_json::json!(true), "{out}");

            // NEGATIVE self-pin: attacker packet + caller-supplied pin
            // naming the ATTACKER key (the old op accepted exactly
            // this and returned valid:true) — refused as rejected.
            let mut self_pin = pkt(&forged);
            self_pin["pinned_role"] = serde_json::json!("Master");
            self_pin["pinned_pubkey"] = serde_json::json!(forged.signer_pubkey);
            self_pin["expected_binding"] = serde_json::to_value(binding()).unwrap();
            self_pin["now"] = serde_json::json!(1_500);
            assert!(
                call(&org, "dispatcher", self_pin).is_err(),
                "caller-supplied trust fields must be rejected"
            );

            // Attacker packet alone: host pin refuses it.
            let out = call(&org, "dispatcher", pkt(&forged)).unwrap();
            assert_eq!(out["valid"], serde_json::json!(false), "{out}");

            // Each trust field individually is rejected, even with a
            // legit packet (no partial caller control of the boundary).
            for (k, v) in [
                ("now", serde_json::json!(1_500)),
                ("pinned_pubkey", serde_json::json!(real.signer_pubkey)),
                ("pinned_role", serde_json::json!("Master")),
                ("expected_binding", serde_json::to_value(binding()).unwrap()),
            ] {
                let mut input = pkt(&real);
                input[k] = v;
                assert!(
                    call(&org, "dispatcher", input).is_err(),
                    "{k} must be rejected"
                );
            }

            // Host-bound caller identity must match enrolled binding.
            let out = call(&org, "mallory", pkt(&real)).unwrap();
            assert_eq!(out["valid"], serde_json::json!(false), "{out}");

            // Fail-closed shell: no trust enrolled, legit packet refused.
            assert!(call(&organelle(), "dispatcher", pkt(&real)).is_err());
        }

        #[test]
        fn row30_host_clock_governs_expiry() {
            let legit = fast_ks();
            let verdict = pt_forged::gate(
                "golden path regression gate passes on the proof kernel",
                "VERIFIED",
                true,
            );
            let real =
                super::super::sign_verdict_bound(&legit, KeyRole::Master, binding(), &verdict)
                    .unwrap();
            fn late_clock() -> u64 {
                2_500
            } // host time past expiry
            let trust = super::super::HostVerdictTrust::with_clock(
                KeyRole::Master,
                real.signer_pubkey.clone(),
                binding(),
                late_clock,
            )
            .unwrap();
            let org = organelle_with_trust(trust);
            let out = call(
                &org,
                "dispatcher",
                serde_json::json!({
                "signed_verdict": serde_json::to_value(&real).unwrap() }),
            )
            .unwrap();
            assert_eq!(out["valid"], serde_json::json!(false), "{out}");
            // Bad enrollment refused at construction.
            assert!(super::super::HostVerdictTrust::new(KeyRole::Master, "zz", binding()).is_err());
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::{organelle, organelle_with_trust};
