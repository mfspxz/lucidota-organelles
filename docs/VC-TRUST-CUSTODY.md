# vc trust custody — row 30 composition wiring

Status: implemented 2026-12-24 (wave 5-6). Code:
`crates/organelle-composition/src/lib.rs`
(`verified_context_trust_from_json` / `_from_file`, env parser,
`ProductionConfig.vc_trust`), op boundary in
`crates/ref-verified-context/src/lib.rs`, trust type
`HostVerdictTrust` in `crates/ref-verified-context/src/compose.rs`.
Tests: `crates/organelle-composition/tests/vc_trust_wiring.rs`.

## What is enrolled

`vc` verifies bound gate verdicts (`verify_signed_verdict_bound`)
against a host-enrolled trust root: pinned signer role + public
key, one expected `VerdictBinding` (purpose, epoch, issued/expires,
caller, operation, state digest), and the host clock. None of
these ever come from caller/op input — the op refuses
`pinned_role` / `pinned_pubkey` / `expected_binding` / `now`
fields, and the binding caller is checked against the host-bound
`CallContext` identity.

Composition registers:

- enrollment present → `organelle_with_trust(trust)` (positive path);
- enrollment absent → fail-closed shell; every verification refused;
- enrollment present but bad → **startup refuses**. Bad enrollment
  never downgrades to the shell, because a silent downgrade hides
  operator intent and a silent upgrade would be worse.

## Enrollment sources (host config only)

Exactly one of:

- `ORGANELLE_VC_TRUST_FILE=/path/to/vc-trust.json`
- `ORGANELLE_VC_TRUST_JSON=<inline JSON>`

Both set, either empty, unreadable, malformed, wrong version,
unknown fields, bad pubkey, empty purpose/caller/operation,
non-digest `state_digest`, expired binding, or binding issued
beyond a 300 s clock-skew allowance → startup refusal, in every
profile. Supplying enrollment under `mcp13` (which does not
register `vc`) also refuses: enrolled intent is never dropped
silently.

Schema (version 1, unknown fields denied):

```json
{
  "version": 1,
  "pinned_role": "Master",
  "pinned_pubkey_hex": "<64 hex chars>",
  "expected_binding": {
    "purpose": "release-gate",
    "epoch": 7,
    "issued_at": 0,
    "expires_at": 0,
    "caller": "dispatcher",
    "operation": "promote",
    "state_digest": "<64 hex chars>"
  }
}
```

`pinned_role` is `Master` | `Personal` | `Void` (keystore roles).

## Custody rules

1. **No secrets in enrollment.** The pin is a public key. Private
   key material belongs in the keystore (`ks`, encrypted at rest),
   never in this file, env, receipts, or logs. The schema has no
   secret field; smuggling one in is an unknown field and refuses
   startup.
2. **Integrity is the custody property.** Whoever can write the
   enrollment chooses the trust root. File form therefore opens
   once with O_NOFOLLOW|O_NONBLOCK and checks the opened fd
   (wave6, closing the check-then-open TOCTOU): regular file,
   ≤ 64 KiB bounded read, not group/world-writable, owned by root
   or the effective uid, parent directory root/euid-owned and
   not world-writable unless sticky (group-writable operator dirs are a documented residual). Keep it owner-writable only
   (e.g. `0600`/`0644` under an operator-owned directory); prefer
   the file form over inline env, since env is visible to child
   processes and process listings on some systems — inline exists
   for surfaces that only pass env.
3. **The binding is a short-lived authorization scope, not a
   standing grant.** It names exactly one caller/operation/state
   and a validity window. Enroll per gate/promotion, with the
   shortest window that covers the operation. An expired binding
   refuses startup (stale enrollment is an operator error to
   surface, not a state to serve from); a host running past expiry
   returns `valid:false`.
4. **Rotation = re-enroll + restart.** Replace the file (new pin
   and/or binding) and restart the host. There is no hot reload
   and no caller-triggered re-pin; that absence is deliberate.
5. **Revocation = remove enrollment + restart** (shell refuses
   everything) or enroll a binding whose window has not opened —
   removal is the clean form. Compromised signer key: remove
   enrollment first, then rotate the keystore key; verdicts signed
   by the old key stop verifying as soon as the pin changes.
6. **Provenance of the pin.** The operator obtains
   `pinned_pubkey_hex` from the keystore that will sign
   (out-of-band from the verdict packet). Copying the pubkey out
   of a presented packet is self-pinning and defeats the control;
   the op boundary exists precisely to make that unrepresentable
   at call time, but enrollment-time provenance remains an
   operator responsibility this code cannot check.

## Known limits (UNKNOWN / not claimed)

- **Single binding.** One enrollment = one expected binding. A
  host verifying verdicts for several purposes/callers/states
  needs a multi-binding trust registry with per-binding custody;
  not built here, not implied by this wiring.
- **No enrollment signature.** File integrity rests on filesystem
  custody (rule 2), not on a signed enrollment record. If the
  config directory is shared, this is insufficient — that
  deployment shape needs signed enrollment first.
- **Clock trust.** Expiry uses the host system clock. A host with
  a manipulated clock can extend a window; time-source hardening
  is out of scope here.
- Custody of the signing key itself (passphrase, backup, unlock)
  is the keystore's domain and an operator decision; nothing here
  changes it.
