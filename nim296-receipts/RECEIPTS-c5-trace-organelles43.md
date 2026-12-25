# C5 TRACE integration receipt — organelles 45/95 (2026-12-24)

No NIM fired. Source: nim-third-1000 quarantine/results.jsonl (95 usable TRACE of 100 TRACE at finish;
93 at lane start, R015/R017 landed mid-lane and were folded in; 5 TRACE error), mapped to C5 slots by
ledger source_job; binding re-verified per slot by job id across ledger, calls.csv, binding-manifest
(staged sha recomputed), and staged prompt Job ID + Registry identity (row/registry_id/owner) — 0 row
mismatches. Content exceptions pinned: C5-R009 registry_id mismatch, C5-R026 unparseable JSON.
Remaining 50 usable TRACE slots are other repos, untouched here.

Adjudication: vs current source, transport/equivalence angle (composition registration / surface /
typed dispatcher / equivalence harness / guardwire dispatcher+fence). Probe:
`nim296-receipts/probe_c5_trace_organelles43.py --self-test` — 691 checks, 0 errors, negative controls
(permuted row, bogus anchor) detected. Cargo not run: MemAvailable <800MB build floor at probe time.

Result: 36 integrated + 9 integrated-blocker-receipt = 45 slots. Adjudication 39 PROVEN / 3 DISPROVEN / 3 UNKNOWN.

| slot | job | adjudication | status | blocker/residual |
|---|---|---|---|---|
| C5-R001 | LUC-NIM-1000-0029 | PROVEN | integrated-blocker-receipt | operator gate: Zack chooses per-boot key vs operator-held stable key+FileReplayStore custody/rotation |
| C5-R002 | LUC-NIM-1000-0034 | PROVEN | integrated |  |
| C5-R003 | LUC-NIM-1000-0032 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; anchor/rewind detection exists in full source |
| C5-R004 | LUC-NIM-1000-0027 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; batch single-sync_all + BatchAck in full source |
| C5-R005 | LUC-NIM-1000-0046 | PROVEN | integrated-blocker-receipt | operator gate: Zack key-custody/rotation decision for production keystore |
| C5-R007 | LUC-NIM-1000-0018 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; live admission caller is organelle-host register path |
| C5-R008 | LUC-NIM-1000-0035 | PROVEN | integrated |  |
| C5-R009 | LUC-NIM-1000-0036 | UNKNOWN | integrated-blocker-receipt | production RoleStateOracle/GovernAuthorizer impls absent (test doubles only, GAP F4-G1/G2); content registry_id also mismatches calls.csv |
| C5-R010 | LUC-NIM-1000-0042 | PROVEN | integrated | model DISPROVEN on denial-shape agreement reversed: hostile harness cross-compares denial receipt shapes across transports |
| C5-R011 | LUC-NIM-1000-0039 | PROVEN | integrated |  |
| C5-R012 | LUC-NIM-1000-0040 | PROVEN | integrated |  |
| C5-R013 | LUC-NIM-1000-0041 | PROVEN | integrated |  |
| C5-R014 | LUC-NIM-1000-0037 | PROVEN | integrated |  |
| C5-R015 | LUC-NIM-1000-0113 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; integer conservation + real-entry refusal in full source |
| C5-R016 | LUC-NIM-1000-0114 | PROVEN | integrated |  |
| C5-R017 | LUC-NIM-1000-0115 | PROVEN | integrated |  |
| C5-R018 | LUC-NIM-1000-0030 | PROVEN | integrated |  |
| C5-R020 | LUC-NIM-1000-0100 | PROVEN | integrated |  |
| C5-R021 | LUC-NIM-1000-0047 | PROVEN | integrated-blocker-receipt | operator gate: Zack key-custody decision for production credentials behind broker |
| C5-R022 | LUC-NIM-1000-0101 | PROVEN | integrated |  |
| C5-R023 | LUC-NIM-1000-0102 | PROVEN | integrated |  |
| C5-R024 | LUC-NIM-1000-0103 | PROVEN | integrated |  |
| C5-R026 | LUC-NIM-1000-0117 | UNKNOWN | integrated-blocker-receipt | quarantine content is unparseable JSON (Expecting ',' delimiter char 3608); needs refire/repair, no firing in this lane |
| C5-R029 | LUC-NIM-1000-0104 | DISPROVEN | integrated-blocker-receipt | kernel_signature_valid is caller-asserted; production wiring must earn it via ref-verified-context |
| C5-R030 | LUC-NIM-1000-0015 | PROVEN | integrated | model UNKNOWN resolved: op boundary refuses caller-supplied pin/binding/clock, fail-closed without host trust |
| C5-R031 | LUC-NIM-1000-0105 | PROVEN | integrated |  |
| C5-R032 | LUC-NIM-1000-0106 | PROVEN | integrated-blocker-receipt | operator gate: Zack ontology decision (GO-50/D-25/CO-25 semantics) |
| C5-R033 | LUC-NIM-1000-0107 | PROVEN | integrated-blocker-receipt | operator gate: Zack ontology decision; term content unchanged by lane |
| C5-R034 | LUC-NIM-1000-0108 | PROVEN | integrated | typed organelle: transport via typed surfaces, not composition reg! |
| C5-R035 | LUC-NIM-1000-0109 | PROVEN | integrated | typed organelle: transport via typed surfaces, not composition reg! |
| C5-R036 | LUC-NIM-1000-0025 | UNKNOWN | integrated-blocker-receipt | live model qualification UNKNOWN: requires authorized NIM fire, forbidden in this lane |
| C5-R037 | LUC-NIM-1000-0110 | DISPROVEN | integrated | claim 'ALL small ref organelles' overgeneralizes from one cited crate; composition registers a named subset per profile |
| C5-R061 | LUC-NIM-1000-0054 | PROVEN | integrated |  |
| C5-R062 | LUC-NIM-1000-0055 | DISPROVEN | integrated | sole-seam claim false: dispatcher raw-injection exception + graphapp selfcorrect inject bypass execute_injection |
| C5-R063 | LUC-NIM-1000-0056 | PROVEN | integrated | model citation range 188-307 does not cover materialize (518); anchors verified in full source |
| C5-R064 | LUC-NIM-1000-0057 | PROVEN | integrated |  |
| C5-R065 | LUC-NIM-1000-0058 | PROVEN | integrated |  |
| C5-R281 | LUC-NIM-1000-0038 | PROVEN | integrated | ref-guards has no organelle/transport of its own; reachable via guardwire-graph seams |
| C5-R283 | LUC-NIM-1000-0096 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; apply_landlock + set_rlimit_nofile complete in full source |
| C5-R285 | LUC-NIM-1000-0044 | PROVEN | integrated |  |
| C5-R289 | LUC-NIM-1000-0045 | PROVEN | integrated | model CUSTODY_BLOCKED was excerpt-bound; cancel token + grace + kill in full source |
| C5-R290 | LUC-NIM-1000-0094 | PROVEN | integrated |  |
| C5-R292 | LUC-NIM-1000-0095 | PROVEN | integrated |  |
| C5-R294 | LUC-NIM-1000-0049 | PROVEN | integrated |  |
| C5-R295 | LUC-NIM-1000-0028 | PROVEN | integrated |  |

Notable corrections vs model verdicts: R003/R004/R007/R015/R030/R283/R289 CUSTODY_BLOCKED/UNKNOWN were
excerpt-window limits, resolved against full local source. R010 model DISPROVEN reversed (hostile harness
does cross-compare denial shapes). R037 'ALL ref organelles' and R062 'sole injection seam' DISPROVEN as
stated (dispatcher raw-injection exception, graphapp inject). R063 citation range did not cover materialize.
