# Canon S5 — receipt envelope plan (disjoint from S3)

Status: PLAN + characterization only. No envelope type, no receipt
migration, no digest change in the S3 commit (canon rule: never S2/S3+S5
same commit). Implementation is a later, separately verified commit.

## Inventory (2026-12-24, grep `pub struct/enum *Receipt`)
Host chain: organelle-host `Receipt`/`ReceiptKind`/`ReceiptAnchor`;
typed `DenialReceipt`; fabric `EvidenceReceipt`, `EffectReceipt`,
fabric-dispatch `Receipt`/`ReceiptStore`; model `CallReceipt`,
validated `Receipt`; broker `BrokerReceipt`; epistemic `OracleReceipt`,
`ShieldReceipt`; ontology-core `ReceiptBinding`/`ReconciliationReceipt`;
guardwire `ReceiptRef`; workflow `StepReceiptTemplate`/`ReceiptSchema`.
>=12 receipt shapes, no common envelope. Only host Receipt is
hash-chained/content-addressed today.

## Proposed envelope (additive wrapper, never rewrite bodies)
`{envelope_version:1, receipt_type, receipt_id, prev_id?, actor,
principal, ts, seq?, body_digest, body}` where body_digest =
sha256(canonical_json_checked(body)) (S2 total/checked rules; floats
refused or total-encoded per producer class, never legacy preimage).
Producer body bytes preserved verbatim inside `body`; envelope id =
sha256(canonical(envelope minus id)). Old chains verify by old rules
forever; envelope presence never promotes truth/valence.

## Sequence
1. Characterization tests pin current serialized field sets + ids
   (this wave: host Receipt field set; canon_golden id vector).
2. Envelope type in ontology-core-adjacent std-only crate or
   organelle-manifest; roundtrip + tamper + unknown-version refusal.
3. Adapters per producer, one crate per commit, differential:
   enveloped body_digest == producer's own digest where one exists.
4. Verifier accepts bare (legacy) and enveloped; mixed chain test;
   comparator-mutation negative control (mutated body/type/actor fails).
5. Only then consider new producers emitting envelope natively.

## Refusals / gates
Unknown envelope_version or receipt_type: refuse, never guess.
Actor != principal: refuse at append (existing guardwire rule).
No ontology label, valence, or truth semantics change in S5.
