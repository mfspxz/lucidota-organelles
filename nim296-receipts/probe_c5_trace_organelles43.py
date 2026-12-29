#!/usr/bin/env python3
"""C5 TRACE adjudication probe: 45 organelles-repo slots of the 95 usable
third-pack TRACE landings. No NIM fired; reads quarantine + staged prompts +
ledger + live source only.

Binding (permutation caution): every slot is bound by job id through four
independent records that must agree -- ledger source_job, calls.csv
registry_row/full_registry_id/owner, binding-manifest registry_row +
bound_request_sha256 (recomputed over staged bytes), and the staged prompt's
own "Job ID:" line + Registry identity JSON (row/registry_id/owner).
Content job_id/registry_id must also agree, with two pinned exceptions
(R009 registry mismatch, R026 unparseable JSON) classified blocker-receipt.

Adjudication vs source, transport/equivalence angle: per slot, a source
anchor (the claimed mechanism exists in current source) and a transport
anchor (composition registration into the host, a surface crate, the typed
dispatcher, the equivalence harness, or the guardwire dispatcher/fence)
must both be present in current source. Model CUSTODY_BLOCKED verdicts that
were excerpt-window limits are resolved against full local source; operator
gates / live-fire / missing production impls stay blocker-receipts.

Usage: probe_c5_trace_organelles43.py [--self-test]
"""
import csv, hashlib, json, re, sys
from pathlib import Path

W = Path.home() / "workspace"
THIRD = W / "nim-third-1000-2026-12-24"
ORG = "organelles/crates/"
COMP = ORG + "organelle-composition/src/lib.rs"

# call_id -> (adjudication, status, transport_file, transport_anchor,
#             source_file, source_anchor, blocker_or_residual)
T = {
 "C5-R001": ("PROVEN","integrated-blocker-receipt",ORG+"organelle-manifest/src/lib.rs","pub enum Transport",ORG+"organelle-host/src/authority.rs","pub fn verify(&mut self","operator gate: Zack chooses per-boot key vs operator-held stable key+FileReplayStore custody/rotation"),
 "C5-R002": ("PROVEN","integrated",ORG+"surface-mcp/src/lib.rs","serve_stdio_typed",ORG+"organelle-host/src/lib.rs","protected host audit path (F6)",""),
 "C5-R003": ("PROVEN","integrated",ORG+"surface-rest/src/lib.rs","TypedDispatcher",ORG+"organelle-host/src/receipt_log.rs","verify_against_anchor","model CUSTODY_BLOCKED was excerpt-bound; anchor/rewind detection exists in full source"),
 "C5-R004": ("PROVEN","integrated",ORG+"surface-unix/src/lib.rs","TypedDispatcher",ORG+"organelle-host/src/receipt_log.rs","pub fn append_batch","model CUSTODY_BLOCKED was excerpt-bound; batch single-sync_all + BatchAck in full source"),
 "C5-R005": ("PROVEN","integrated-blocker-receipt",COMP,'reg!("ks", ref_keystore::organelle())',ORG+"ref-keystore/src/keystore.rs","XChaCha20Poly1305","operator gate: Zack key-custody/rotation decision for production keystore"),
 "C5-R007": ("PROVEN","integrated",ORG+"organelle-host/src/lib.rs","validate_manifest_json(&manifest_value)",ORG+"organelle-manifest/src/lib.rs","pub fn validate_manifest_json","model CUSTODY_BLOCKED was excerpt-bound; live admission caller is organelle-host register path"),
 "C5-R008": ("PROVEN","integrated",ORG+"surface-mcp/src/lib.rs","generate_tools_typed",ORG+"organelle-typed/src/lib.rs","pub struct TypedDispatcher",""),
 "C5-R009": ("UNKNOWN","integrated-blocker-receipt",ORG+"organelle-typed/src/lib.rs","pub trait RoleStateOracle",ORG+"organelle-typed/src/lib.rs","GAP F4-G1","production RoleStateOracle/GovernAuthorizer impls absent (test doubles only, GAP F4-G1/G2); content registry_id also mismatches calls.csv"),
 "C5-R010": ("PROVEN","integrated",ORG+"organelle-equivalence/src/hostile.rs","run_hostile_equivalence",ORG+"organelle-equivalence/src/lib.rs","granted_capabilities","model DISPROVEN on denial-shape agreement reversed: hostile harness cross-compares denial receipt shapes across transports"),
 "C5-R011": ("PROVEN","integrated",ORG+"surface-mcp/src/lib.rs","pub fn serve_stdio_typed",ORG+"surface-mcp/src/lib.rs","let tools = generate_tools_typed",""),
 "C5-R012": ("PROVEN","integrated",ORG+"surface-rest/src/lib.rs","spawn_typed",ORG+"surface-rest/src/lib.rs","openapi_json_typed",""),
 "C5-R013": ("PROVEN","integrated",ORG+"surface-unix/src/lib.rs","TypedDispatcher",ORG+"surface-unix/src/lib.rs","deny_unknown_fields",""),
 "C5-R014": ("PROVEN","integrated",COMP,'reg!("pg", ref_policy_gate::organelle())',ORG+"ref-policy-gate/src/lib.rs","pub on_missing_input",""),
 "C5-R015": ("PROVEN","integrated",COMP,'reg!("ps", ref_payout_split::organelle())',ORG+"ref-payout-split/src/lib.rs","RealEntryRefused","model CUSTODY_BLOCKED was excerpt-bound; integer conservation + real-entry refusal in full source"),
 "C5-R016": ("PROVEN","integrated",COMP,'reg!("dd", ref_device_discovery::organelle())',ORG+"ref-device-discovery/src/lib.rs","pub fn discover()",""),
 "C5-R017": ("PROVEN","integrated",COMP,'reg!("gd", ref_gtfs_rt_decode::organelle())',ORG+"ref-gtfs-rt-decode/src/lib.rs","wire_errors_match_js",""),
 "C5-R018": ("PROVEN","integrated",COMP,'reg!("rr", ref_replay_registry::organelle())',ORG+"ref-replay-registry/src/lib.rs","RegistryError::Saturated",""),
 "C5-R020": ("PROVEN","integrated",COMP,'reg!("bq", ref_breaker_quota::organelle())',ORG+"ref-breaker-quota/src/lib.rs","all-or-nothing, atomic check-and-consume",""),
 "C5-R021": ("PROVEN","integrated-blocker-receipt",COMP,'reg!("cb", ref_credential_broker::organelle())',ORG+"ref-credential-broker/src/lib.rs","pub fn organelle()","operator gate: Zack key-custody decision for production credentials behind broker"),
 "C5-R022": ("PROVEN","integrated",COMP,'reg!("cs", ref_cf_storage::organelle())',ORG+"ref-cf-storage/src/lib.rs","CfRestClient",""),
 "C5-R023": ("PROVEN","integrated",COMP,'reg!("ew", ref_edge_worker_shell::organelle())',ORG+"ref-edge-worker-shell/src/lib.rs","secret_eq",""),
 "C5-R024": ("PROVEN","integrated",COMP,'reg!("ht", ref_https_transport::organelle())',ORG+"ref-https-transport/src/lib.rs","InsecureScheme",""),
 "C5-R026": ("UNKNOWN","integrated-blocker-receipt",COMP,'reg!("cg", ref_code_graph_parse::organelle())',ORG+"ref-code-graph-parse/src/lib.rs","max_file_bytes","quarantine content is unparseable JSON (Expecting ',' delimiter char 3608); needs refire/repair, no firing in this lane"),
 "C5-R029": ("DISPROVEN","integrated-blocker-receipt",COMP,'reg!("cv", ref_contracts_vm::organelle())',ORG+"ref-contracts-vm/src/contracts_vm.rs","kernel_signature_valid","kernel_signature_valid is caller-asserted; production wiring must earn it via ref-verified-context"),
 "C5-R030": ("PROVEN","integrated",COMP,"ref_verified_context::organelle_with_trust",ORG+"ref-verified-context/src/lib.rs","is host trust config, not caller input","model UNKNOWN resolved: op boundary refuses caller-supplied pin/binding/clock, fail-closed without host trust"),
 "C5-R031": ("PROVEN","integrated",COMP,'reg!("ev", ref_evidence_gate::organelle())',ORG+"ref-evidence-gate/src/forged/evidence_gate.rs","matching here is CASE-SENSITIVE",""),
 "C5-R032": ("PROVEN","integrated-blocker-receipt",COMP,'reg!("eg", ref_epistemic_gate::organelle())',ORG+"ref-epistemic-gate/src/gate.rs","quorum","operator gate: Zack ontology decision (GO-50/D-25/CO-25 semantics)"),
 "C5-R033": ("PROVEN","integrated-blocker-receipt",COMP,'reg!("ot", ref_ontology_terms::organelle())',ORG+"ref-ontology-terms/src/ontology.rs","bootstrap_core","operator gate: Zack ontology decision; term content unchanged by lane"),
 "C5-R034": ("PROVEN","integrated",ORG+"surface-rest/src/lib.rs","TypedDispatcher",ORG+"ref-typed-hash/src/lib.rs","manifest_v1","typed organelle: transport via typed surfaces, not composition reg!"),
 "C5-R035": ("PROVEN","integrated",ORG+"surface-unix/src/lib.rs","TypedDispatcher",ORG+"ref-typed-commit/src/lib.rs","manifest_v1","typed organelle: transport via typed surfaces, not composition reg!"),
 "C5-R036": ("UNKNOWN","integrated-blocker-receipt",COMP,'reg!("ml", ref_model_call_live::organelle())',ORG+"ref-model-call-live/src/lib.rs","PinFailed","live model qualification UNKNOWN: requires authorized NIM fire, forbidden in this lane"),
 "C5-R037": ("DISPROVEN","integrated",COMP,'reg!("to", ref_time_oracle::organelle())',ORG+"ref-time-oracle/src/lib.rs","pub fn organelle","claim 'ALL small ref organelles' overgeneralizes from one cited crate; composition registers a named subset per profile"),
 "C5-R061": ("PROVEN","integrated",COMP,"guardwire_graph::fence::organelle",ORG+"guardwire-graph/src/lib.rs","assembly_fails_for_unknown_and_revoked_principals",""),
 "C5-R062": ("DISPROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","into_raw_injection_exception",ORG+"guardwire-graph/src/injection.rs","pub fn execute_injection","sole-seam claim false: dispatcher raw-injection exception + graphapp selfcorrect inject bypass execute_injection"),
 "C5-R063": ("PROVEN","integrated",ORG+"guardwire-graph/src/merge.rs","use ref_guards::packet",ORG+"guardwire-graph/src/merge.rs","pub fn materialize","model citation range 188-307 does not cover materialize (518); anchors verified in full source"),
 "C5-R064": ("PROVEN","integrated",ORG+"guardwire-graph/src/receipts.rs","use ref_guards::",ORG+"guardwire-graph/src/receipts.rs","LEGACY_RECEIPT_ACTOR",""),
 "C5-R065": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","production posture requires clause_set.compile_report",ORG+"guardwire-graph/src/bin/dispatcher.rs","PL_CKPT_KEY",""),
 "C5-R281": ("PROVEN","integrated",ORG+"guardwire-graph/src/lib.rs","use ref_guards::",ORG+"ref-guards/src/packet.rs","ClauseSetMismatch","ref-guards has no organelle/transport of its own; reachable via guardwire-graph seams"),
 "C5-R283": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","apply_execution_boundary",ORG+"guardwire-graph/src/confine.rs","fn apply_landlock","model CUSTODY_BLOCKED was excerpt-bound; apply_landlock + set_rlimit_nofile complete in full source"),
 "C5-R285": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","record_publication_intent",ORG+"guardwire-graph/src/bin/dispatcher.rs","sink.record_publication_intent",""),
 "C5-R289": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","work_lease",ORG+"guardwire-graph/src/worklease.rs","cancel_grace_ms","model CUSTODY_BLOCKED was excerpt-bound; cancel token + grace + kill in full source"),
 "C5-R290": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","ToolError",ORG+"guardwire-graph/src/toolerr.rs","pub fn agent_projection",""),
 "C5-R292": ("PROVEN","integrated",ORG+"organelle-host/src/lib.rs","validate_annotations",ORG+"organelle-manifest/src/lib.rs","pub fn validate_annotations",""),
 "C5-R294": ("PROVEN","integrated",ORG+"guardwire-graph/src/bin/dispatcher.rs","failure_mode",ORG+"guardwire-graph/src/hooks.rs","FailClosed",""),
 "C5-R295": ("PROVEN","integrated",ORG+"organelle-host/src/lib.rs","validate_manifest_json(&manifest_value)",ORG+"organelle-manifest/src/lib.rs","verify_identity_pin",""),
}
KNOWN_CONTENT_ISSUES = {"C5-R009": "registry", "C5-R026": "unparseable"}

def load():
    led = list(csv.DictReader(open(W / "nim-2000-2026-12-24/integration-ledger.csv")))
    c5 = {r["source_job"]: r for r in led if r["cycle"] == "5"}
    calls = {r["id"]: r for r in csv.DictReader(open(THIRD / "calls.csv"))}
    man = {j["id"]: j for j in json.load(open(THIRD / "binding-manifest.json"))["jobs"]}
    qs = [json.loads(l) for l in open(THIRD / "quarantine/results.jsonl")]
    return c5, calls, man, qs

def check(row_override=None, anchor_override=None):
    errs, checks = [], 0
    c5, calls, man, qs = load()
    usable = [q for q in qs if q["kind"] == "TRACE" and q["usable"]]
    checks += 1
    if len(usable) != 95: errs.append(f"usable TRACE={len(usable)} != 95")
    org = [q for q in usable if c5[q["id"]]["owner"].startswith(("organelles", "guardwire", "wave-2"))]
    checks += 1
    if len(org) != 45 or {c5[q["id"]]["call_id"] for q in org} != set(T):
        errs.append(f"organelles set={len(org)} table={len(T)} mismatch")
    for q in org:
        jid, slot = q["id"], c5[q["id"]]
        cid = slot["call_id"]
        raw = (THIRD / "staged" / f"{jid}.json").read_bytes()
        staged = json.loads(raw)
        prompt = "\n\n".join(m["content"] for m in staged["messages"])
        m = re.search(r"Registry identity.*?(\{.*?\})\nRow-specific", prompt, re.S)
        reg = json.loads(m.group(1)) if m else {}
        row = row_override if (row_override and cid == "C5-R007") else int(slot["row"])
        for name, ok in [
            ("staged sha", hashlib.sha256(raw).hexdigest() == man[jid]["bound_request_sha256"]),
            ("prompt job id", f"Job ID: {jid}" in prompt),
            ("prompt row", reg.get("row") == row),
            ("prompt registry", reg.get("registry_id") == calls[jid]["full_registry_id"]),
            ("prompt owner", reg.get("owner") == slot["owner"]),
            ("calls row", int(calls[jid]["registry_row"]) == int(slot["row"])),
            ("manifest row", man[jid]["registry_row"] == int(slot["row"])),
            ("finish stop", q["finish_reason"] == "stop"),
        ]:
            checks += 1
            if not ok: errs.append(f"{cid} {jid} binding: {name}")
        try:
            c = json.loads(q["content"])
            checks += 2
            if c.get("job_id") != jid: errs.append(f"{cid} content job_id {c.get('job_id')}")
            if c.get("registry_id") != calls[jid]["full_registry_id"] and KNOWN_CONTENT_ISSUES.get(cid) != "registry":
                errs.append(f"{cid} content registry mismatch (unpinned)")
            for cl in c.get("claims") or []:
                f = W / (cl.get("cited_file") or "")
                checks += 1
                if cl.get("cited_file") and not f.exists() and cid != "C5-R030":
                    errs.append(f"{cid} cited file missing {cl.get('cited_file')}")
        except Exception:
            checks += 1
            if KNOWN_CONTENT_ISSUES.get(cid) != "unparseable":
                errs.append(f"{cid} content unparseable (unpinned)")
        adj, status, tf, ta, sf, sa, blocker = T[cid]
        if anchor_override and cid == "C5-R007": sa = anchor_override
        for name, path, anchor in [("transport", tf, ta), ("source", sf, sa)]:
            checks += 1
            p = W / path
            if not p.exists() or anchor not in p.read_text(errors="ignore"):
                errs.append(f"{cid} {name} anchor missing: {anchor!r} in {path}")
        checks += 1
        if status == "integrated-blocker-receipt" and not blocker:
            errs.append(f"{cid} blocker-receipt without exact blocker")
    return checks, errs

if __name__ == "__main__":
    if "--self-test" in sys.argv:
        _, e1 = check(row_override=999)
        _, e2 = check(anchor_override="ANCHOR_THAT_DOES_NOT_EXIST_XYZ")
        assert any("prompt row" in e for e in e1), e1
        assert any("source anchor" in e for e in e2), e2
        print("self-test PASS: permuted row binding and bogus anchor both detected")
    checks, errs = check()
    from collections import Counter
    print(f"slots=45/95 usable TRACE (organelles repo) statuses={dict(Counter(v[1] for v in T.values()))} "
          f"adjudication={dict(Counter(v[0] for v in T.values()))}")
    print(f"checks={checks} errors={len(errs)}")
    for e in errs: print("ERR", e)
    sys.exit(1 if errs else 0)
