# ref-capability-gap (codon `ga`)

Capability-gap detection: normalized missing-set calculation + frequency
counting. Acquired 2026-12-27 (all-night lane W) from the unmapped algo row
`algo:open-sable-capability-gap-detection` as capability 297 — the
metabolism's OBSERVE organ: required vs available in, exact gap out.

Ops (ReadOnly, Proven, all transports, no capability required):
- `gap` `{required:[id], available:[id]}` → `{missing, present, surplus,
  counts, coverage, complete, hashes{required,available,missing}}`
- `frequency` `{items:[id]}` → `{total, distinct, counts[{id,count}]}`
  (count-desc, id-asc tie-break)

Ids normalize: trim, lowercase, collapse `[-_ \t]` runs to `-`; empty ids
reject fail-closed. Set hash = sha256 of sorted unique ids, one per line.
Duplicates dropped are counted in the output, never hidden.

Proof: chain `cap297-ga-acquisition` (production `organelle-rest` Full36 +
`e2e-consumer chain`), receipts in
`~/workspace/allnight-2026-12-26/chain-receipts.md`; full acquisition
record `~/workspace/allnight-2026-12-26/capability-297.md`.
