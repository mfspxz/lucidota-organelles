# NIM-296 row 1 — key custody decision packet (operator gate)

Status: independent work integrated (replay-store hardening + tests
`crates/organelle-host/tests/nim296_rows1_4.rs`); the decision below is
Zack's and is NOT decided by this lane.

## Facts proven by test
- Grant verify derives caller/caps only from the HMAC-verified payload;
  caller-claim mismatch and ungranted caps are denied with receipts.
- Single-use replay key is the verified payload `jti`, not wire bytes:
  uppercase-tag malleability still replays-denied; payload-case breaks MAC.
- `FileReplayStore` fails closed on torn/unterminated tail and on
  whitespace/newline jti poisoning (fixed in this integration; previously
  a poison jti could write malformed lines / forge extra records).
- Per-boot key (`GrantAuthority::new`) + memory store: restart invalidates
  all grants. Stable key (`with_key_and_replay_store`) + file store:
  spent single-use grants stay spent across restarts (existing test).

## Decision required from Zack
Which production composition, and who holds the stable key if chosen:
1. Per-boot CSPRNG key only (grants never survive restart; no custody), or
2. Operator-held stable 256-bit key + durable FileReplayStore (grants and
   spent-jti state survive restart; key custody/rotation/epoch policy
   must be named: storage location, rotation cadence, epoch advancement).
Exact prerequisite: Zack names option 1 or 2 (+ custody/rotation if 2).
Until then production wiring must not silently pick option 2.
