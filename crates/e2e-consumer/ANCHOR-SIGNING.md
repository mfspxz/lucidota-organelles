# Anchor signing spec + custody gate (Wave4-3)

## Honesty rule
`verify` prints **PROVEN** only when a keyed/signed anchor's MAC
verifies, the chain contains the pinned (seq, head_id, count),
AND the receipt is inside the anchored prefix
(`receipt.seq <= anchor.seq`) — the prev-link chain binds that
prefix to the pinned head. A post-anchor receipt
(`seq > anchor.seq`) is **CHAIN-CONSISTENT** at best even under a
valid signed anchor: the anchor attests nothing after its head,
and anyone holding the log can append correctly-linked forged
records there. Re-anchor at a later head to prove later
receipts. Unsigned anchor or no anchor = **CHAIN-CONSISTENT**
only: a full log rewrite can fake an unsigned anchor to match.
Never upgrade the label in reports, receipts, or UI copy.

## Format v1
`SignedAnchor { anchor: ReceiptAnchor, alg: "hmac-sha256",
key_id?: string, mac: hex }` where
`mac = HMAC-SHA256(anchor_key, canonical)` and canonical is the
domain-separated UTF-8:
`organelle-anchor-v1\nformat=<u8>\nseq=<u64>\nhead_id=<hex>\ncount=<usize>\nts=<iso>\n`
Unknown `alg`, non-hex MAC, wrong key, or any tampered anchor
field fails closed (DISPROVEN / refused, never CHAIN-CONSISTENT
fallback when a signed anchor was supplied).

## Custody gate (operator = Zack; rows 1/5/21 class)
- Anchor key generation, storage, rotation, revocation: operator
  only. This crate never generates, stores, logs, or transmits it.
- Key arrives via `--anchor-key-file` (refused if group/world
  accessible; chmod 600) or `ORGANELLE_ANCHOR_KEY` env. Never argv.
- Anchor key SHOULD differ from the grant key: minting authority
  and anchor-attesting authority are separate powers. Sharing one
  key collapses PROVEN to "whoever can mint can also attest".
- `key_id` is bookkeeping for rotation; verifiers obtain the key
  itself out-of-band from the operator. A signed anchor published
  without an independently held key proves nothing to third
  parties — publish anchor + key_id out-of-band (append-only store
  / separate machine), distribute verification key separately.
- Rotation: sign new anchors under new key_id; old anchors remain
  verifiable under the retired key until re-anchored. Compromise
  of the anchor key downgrades all its anchors to
  CHAIN-CONSISTENT retroactively — re-anchor under a fresh key
  from a chain state the operator independently trusts.
- Grant tokens likewise: `--grant-file` (600) or
  `ORGANELLE_GRANT` env; `--grant` on argv is refused outright.
