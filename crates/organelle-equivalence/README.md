# organelle-equivalence

Behavioral-equivalence test harness (library, not an organelle): the same
scenario suites run through native, unix-socket, MCP, and REST adapters —
untyped (`NativeAdapter`/`UnixAdapter`/`McpAdapter`/`RestAdapter`) and
typed (`TypedNativeAdapter`/`TypedUnixAdapter`/`TypedMcpAdapter`/
`TypedRestAdapter`) — plus hostile authority cases (forged, escalated,
wrong-caller, replayed, expired, malformed/empty, and cross-organelle
grants, transport/version/nested-boundary probes).

What each expectation class actually checks:

- `Exact`: canonical-JSON output equals the expected value on every
  transport, and the canonical forms agree across transports. This is
  canonical-form equality, not raw wire-byte equality.
- `Matches`: a predicate (shape/band) holds on each transport
  independently. Predicate outputs are **not** cross-compared, so this
  class does not establish that transports returned the same value.
- `ErrContains`: every transport refuses with a message containing the
  needle. Refusal messages are not cross-compared in the scenario runner.
- Hostile `Deny`: refusal needle + expected verdict + a fresh invocation
  receipt whose shape (verdict/kind/codon/op, and `output_hash` unless
  the reason names the arrival transport) agrees across transports.
  Hostile `Allow` is a positive control: success + receipt shape, with
  output content not compared.
- Typed runs additionally compare receipt payloads across transports
  after stripping transport metadata (receipt id, timestamp, seq, chain
  prev, arrival transport, provenance `produced_at`); truth, provenance
  (minus `produced_at`), hashes, verdict/valence, and granted
  capabilities must agree exactly.

Scope limits: the untyped scenario suite covers 12 codons and the typed
suite 2 (`th`, `tc`), even though `build_host` registers 35 reference
organelles; registration is not equivalence coverage. The lane6/lane9
integration tests in this crate are native-transport bus fixtures, not
cross-transport equivalence. MCP adapters dispatch in-process (no stdio
subprocess); unix and REST adapters use real sockets.

Part of the [lucidota-organelles](https://github.com/mfspxz/lucidota-organelles)
workspace — Lucidota's organelle capability library.

License: MIT
