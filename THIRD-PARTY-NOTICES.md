# Third-Party Notices — Lucidota Organelles

**DRAFT, from audit 2026-12-27 (see LICENCE-AUDIT-2026-12-27.md).**

## In-tree third-party code: none found

Audit of the organelles tree (1,505 tracked files) and the pinned release
bundle (1,360 files) found **no third-party source code vendored in-tree**:

- All 6 in-tree MIT `LICENSE` files are © 2026 Zachary Cameron (root,
  fabric-{dispatch,quota,registry,types}, pl — the latter five
  snapshot-imported from Zack's own dispatch-fabric / proof-ledger repos).
- The 1 Apache-2.0 `LICENSE` (`crates/graphapp/`) covers Zack's own crate;
  its appendix copyright line is still the unfilled Apache template.
  [ZACK: fold graphapp into the dual licence, or keep Apache-2.0 —
  decision sheet Q8. If kept, this file must carry its notice and the
  template line should be completed.]
- All 10 `VENDORED.md` crates source from other Zack workspace trees
  (intra-estate snapshots), not upstream projects.
- No other copyright holder appears anywhere in tracked files.

Nothing in this section removes or alters any third-party licence text;
there were none to preserve in-tree.

## Build-time dependencies (not shipped in the source bundle)

The workspace builds against crates.io dependencies pinned in `Cargo.lock`
(582 packages at audit HEAD; 549 in the bundle-pinned lock, 343–351 of them
registry-sourced). That code is fetched at build time and remains under
each dependency's own licence. This source distribution does not include
it. **If binaries are distributed**, the applicable dependency licences'
notice/attribution requirements attach to that distribution, and a
per-dependency notice list must be generated for the exact lockfile shipped
(the estate's `tools/release-integrity/` is the existing mechanism).
Per-dependency licence verification was **not** performed in this audit —
do not treat "mostly MIT/Apache-2.0" as verified for any specific crate.
