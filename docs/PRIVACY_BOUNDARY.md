# Privacy boundary — shield receipts

Status: engineering boundary statement, 2026-12-23. Not legal advice.
Legal sufficiency (PIPEDA / BC PIPA / Bill C-22 / C-36 posture) is
UNKNOWN until counsel reviews it; that review is a work order, not
a claim made here.

- The server/organelle holds zero user decryption keys. Shield
  receipts carry Ed25519 signatures over canonical, length-prefixed
  payloads whose only payload-derived field is a salted SHA-256
  commitment (`commit_payload`: domain-separated, building-bound,
  per-record salt of at least 16 bytes held outside the chain).
- Raw payloads, PII, and secrets never enter the receipt chain.
  Shredding a record's salt unlinks its commitment without
  breaking chain verification. Residual risk, stated plainly:
  a low-entropy payload plus a leaked salt is dictionary-attackable,
  and salt copies in backups defeat shredding. Salt custody is an
  operational control, not a cryptographic guarantee.
- Receipt metadata is plaintext by design: building id, jurisdiction
  tag, seq, timestamps, status, policy decision, repo head, signer
  key id and epoch. Do not encode personal data in any of those
  fields; the linter validates shapes, not semantics.
- A signature proves who bound the payload. It never proves the
  payload is true, lawful, or compliant. PROVEN status additionally
  requires a proof reference (verifier exit 0 + evidence digest)
  and, through the organelle surface, cannot be minted at all:
  quorum promotion owns PROVEN.
- Verification requires a pinned trust root (pubkey, epoch,
  validity window, revocation) obtained out-of-band from the
  building manifest / keystore. Signer identity asserted inside a
  receipt is never trusted on its own.
