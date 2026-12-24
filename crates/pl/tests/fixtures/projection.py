#!/usr/bin/env python3
"""RFC 6902 operational state projection of the proof ledger.

!!! DEPRECATED (rust-audit 2026-10-10) !!!
Superseded by `pl project` (Rust, proof-ledger/rs/src/projection.rs) —
byte-identical output proven by differential test (parity-ledger: 6 records
covering claim/assertion/verification/orphan-stub/late-claim-merge/unknown-kind).
This file is ARCHIVED, not deleted: it still runs, but new work must use the
Rust implementation. See RUST-AUDIT.md (~/workspace/rust-audit/).

Replays ledger.jsonl into a compact state document by deriving JSON Patch
(RFC 6902) operations from each record and applying them in order.

    python3 projection.py build [--ledger L] [--out O] [--dump-patches P]
    python3 projection.py check [--ledger L] [--out O]   # 0 current / 3 stale / 3 missing

The ledger stays append-only and authoritative; this is the live-query layer.
Writers take flock(2) and write atomically (temp + fsync + rename); readers
never lock and can never observe a torn document. _meta.ledger_hash records
the chain tip the projection was built from, so readers can check currency.
"""
from __future__ import annotations

import argparse
import fcntl
import json
import os
import sys
import time
from datetime import datetime, timezone

SCHEMA = 1
BUILDER = "projection.py v1"

VALID_OPS = {"add", "remove", "replace", "move", "copy", "test"}


def utcnow() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------------------------------------------------------------- JSON Pointer
def escape_pointer(token: str) -> str:
    """RFC 6901 escaping: ~ -> ~0, then / -> ~1 (order matters)."""
    return token.replace("~", "~0").replace("/", "~1")


def unescape_pointer(token: str) -> str:
    return token.replace("~1", "/").replace("~0", "~")


def resolve(doc: dict, pointer: str):
    """Resolve a JSON Pointer against a doc; raise KeyError/IndexError."""
    if pointer == "":
        return doc
    if not pointer.startswith("/"):
        raise ValueError(f"invalid JSON pointer: {pointer!r}")
    cur = doc
    for raw in pointer[1:].split("/"):
        tok = unescape_pointer(raw)
        if isinstance(cur, dict):
            cur = cur[tok]
        elif isinstance(cur, list):
            cur = cur[int(tok)]
        else:
            raise KeyError(tok)
    return cur


def _parent(doc: dict, pointer: str):
    if not pointer.startswith("/") or pointer == "":
        raise ValueError(f"cannot address parent of {pointer!r}")
    head, _, raw = pointer[1:].rpartition("/")
    parent = resolve(doc, "" if head == "" and raw == pointer[1:] else "/" + head if head else "")
    return parent, unescape_pointer(raw)


def apply_patch(doc: dict, ops: list[dict]) -> dict:
    """Apply RFC 6902 ops to doc in place; return doc. Raises on invalid op."""
    for op in ops:
        name = op.get("op")
        path = op.get("path")
        if name not in VALID_OPS or not isinstance(path, str):
            raise ValueError(f"invalid patch op: {op!r}")
        if name == "add":
            parent, key = _parent(doc, path)
            if isinstance(parent, dict):
                parent[key] = op["value"]
            elif isinstance(parent, list):
                parent.insert(int(key) if key != "-" else len(parent), op["value"])
            else:
                raise TypeError(f"add target not a container: {path}")
        elif name == "replace":
            parent, key = _parent(doc, path)
            if isinstance(parent, dict):
                if key not in parent:
                    raise KeyError(f"replace target missing: {path}")
                parent[key] = op["value"]
            elif isinstance(parent, list):
                parent[int(key)] = op["value"]
            else:
                raise TypeError(f"replace target not a container: {path}")
        elif name == "remove":
            parent, key = _parent(doc, path)
            if isinstance(parent, dict):
                del parent[key]
            else:
                parent.pop(int(key))
        else:
            raise ValueError(f"unsupported op in projection: {name}")
    return doc


# ------------------------------------------------------- record -> patch ops
def claim_view(rec: dict) -> dict:
    return {
        "id": rec["id"],
        "subject": rec.get("subject"),
        "text": rec.get("text"),
        "actor": rec.get("actor"),
        "first_observed_at": rec.get("observed_at"),
        "last_observed_at": rec.get("observed_at"),
        "state": "claimed",
        "last_evidence": None,
        "assertions": 0,
        "verifications": 0,
        "last_verification": None,
        "probe_targets": [],
        "stub": False,
    }


def stub_view(claim_id: str, observed_at: str | None) -> dict:
    v = claim_view({"id": claim_id})
    v.update({"stub": True, "first_observed_at": observed_at,
              "last_observed_at": observed_at})
    return v


def derive_ops(rec: dict, doc: dict) -> list[dict]:
    """Derive RFC 6902 ops for one ledger record against the current doc.

    Pure: reads doc, never mutates it. The caller applies the returned ops.
    """
    kind = rec.get("kind")
    ops: list[dict] = []
    if kind == "claim":
        cid = rec["id"]  # KeyError -> caught by replay(), recorded in _meta
        base = "/claims/" + escape_pointer(cid)
        try:
            existing = resolve(doc, base)
        except KeyError:
            existing = None
        if existing is None:
            ops.append({"op": "add", "path": base, "value": claim_view(rec)})
            return ops
        # Late claim after orphan assertions: a stub view already exists.
        # Merge instead of clobbering — preserve accumulated evidence
        # (assertions/verifications/targets). First observation wins for
        # first_observed_at; the new record's observed_at is the latest.
        merged = claim_view(rec)
        for k in ("assertions", "verifications", "probe_targets",
                  "last_evidence", "last_verification"):
            merged[k] = existing.get(k, merged[k])
        if existing.get("first_observed_at"):
            merged["first_observed_at"] = existing["first_observed_at"]
        ops.append({"op": "replace", "path": base, "value": merged})
        return ops
    if kind in ("assertion", "verification"):
        cid = rec.get("claim_id")
        if cid is None:
            return ops
        base = "/claims/" + escape_pointer(cid)
        try:
            view = resolve(doc, base)
        except KeyError:
            view = None
        if view is None:
            stub = stub_view(cid, rec.get("observed_at"))
            ops.append({"op": "add", "path": base, "value": stub})
            view = stub
        if rec.get("observed_at"):
            ops.append({"op": "replace", "path": base + "/last_observed_at",
                        "value": rec["observed_at"]})
        if kind == "assertion":
            if rec.get("state"):
                ops.append({"op": "replace", "path": base + "/state",
                            "value": rec["state"]})
            ops.append({"op": "replace", "path": base + "/last_evidence",
                        "value": rec.get("evidence")})
            ops.append({"op": "replace", "path": base + "/assertions",
                        "value": view["assertions"] + 1})
        else:  # verification
            ops.append({"op": "replace", "path": base + "/last_verification",
                        "value": {
                            "result": rec.get("result"),
                            "exit_code": rec.get("exit_code"),
                            "duration_ms": rec.get("duration_ms"),
                            "observed_at": rec.get("observed_at"),
                        }})
            ops.append({"op": "replace", "path": base + "/verifications",
                        "value": view["verifications"] + 1})
        if rec.get("target") and rec["target"] not in view["probe_targets"]:
            ops.append({"op": "replace", "path": base + "/probe_targets",
                        "value": view["probe_targets"] + [rec["target"]]})
        return ops
    return ops  # unknown kinds derive nothing; ledger stays authoritative


# ------------------------------------------------------------------- builder
def fresh_doc() -> dict:
    return {"schema": SCHEMA, "claims": {}, "_meta": {}}


class _TornTail(ValueError):
    """Last non-empty line failed to parse: a concurrent append likely
    tore it. Retrying the read almost always heals it."""


def _read_ledger_once(path: str) -> list[dict]:
    with open(path, "r", encoding="utf-8") as f:
        try:
            fcntl.flock(f.fileno(), fcntl.LOCK_SH)
            raw = f.read().splitlines()
        finally:
            fcntl.flock(f.fileno(), fcntl.LOCK_UN)
    records = []
    lines = [(ln, line.strip()) for ln, line in enumerate(raw, 1)]
    nonempty = [(ln, line) for ln, line in lines if line]
    for idx, (ln, line) in enumerate(nonempty):
        try:
            records.append(json.loads(line))
        except json.JSONDecodeError as e:
            if idx == len(nonempty) - 1:
                raise _TornTail(f"{path}:{ln}: torn tail: {e}") from e
            raise ValueError(f"{path}:{ln}: bad JSON: {e}") from e
    return records


def read_ledger(path: str, retries: int = 3) -> list[dict]:
    """Read ledger records. Tolerates a torn tail from a concurrent
    non-locking writer: retries a few times, then fails closed."""
    last: ValueError | None = None
    for _ in range(retries):
        try:
            return _read_ledger_once(path)
        except _TornTail as e:
            last = e
            time.sleep(0.05)
    assert last is not None
    raise last


def replay(records: list[dict], now: str | None = None) -> tuple[dict, list[list[dict]]]:
    """Fold records into a state doc via derived RFC 6902 ops.

    Returns (doc, patch_log) where patch_log[i] is the op list derived
    from records[i]. A malformed record no longer kills the whole replay:
    it is skipped and reported in _meta.errors (the ledger stays
    authoritative; the projection is the lossy live-query layer).
    """
    doc = fresh_doc()
    patch_log: list[list[dict]] = []
    errors: list[dict] = []
    for i, rec in enumerate(records):
        try:
            ops = derive_ops(rec, doc)
            apply_patch(doc, ops)
        except Exception as e:  # noqa: BLE001 — per-record isolation
            errors.append({"record": i,
                           "id": rec.get("id") or rec.get("claim_id"),
                           "error": f"{type(e).__name__}: {e}"})
            ops = []
        patch_log.append(ops)
    tip = records[-1].get("hash") if records else None
    doc["_meta"] = {
        "ledger_hash": tip,
        "ledger_records": len(records),
        "built_at": now or utcnow(),
        "builder": BUILDER,
        "errors": errors,
    }
    return doc, patch_log


def atomic_write_json(path: str, doc: dict) -> None:
    """Write doc atomically under an exclusive flock; readers never lock."""
    lock_path = path + ".lock"
    tmp_path = f"{path}.tmp.{os.getpid()}"
    with open(lock_path, "a") as lockf:
        fcntl.flock(lockf.fileno(), fcntl.LOCK_EX)
        try:
            with open(tmp_path, "w", encoding="utf-8") as f:
                json.dump(doc, f, indent=1, sort_keys=True, ensure_ascii=False)
                f.write("\n")
                f.flush()
                os.fsync(f.fileno())
            os.rename(tmp_path, path)
        finally:
            try:
                os.unlink(tmp_path)
            except FileNotFoundError:
                pass
            fcntl.flock(lockf.fileno(), fcntl.LOCK_UN)


def build(ledger_path: str, out_path: str, now: str | None = None) -> dict:
    records = read_ledger(ledger_path)
    doc, _ = replay(records, now=now)
    atomic_write_json(out_path, doc)
    return doc


def read_projection(path: str) -> dict:
    """Lock-free read. Atomic rename means we only ever see complete docs."""
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def ledger_tip(path: str) -> tuple[str | None, int]:
    records = read_ledger(path)
    if not records:
        return None, 0
    return records[-1].get("hash"), len(records)


def check(ledger_path: str, out_path: str) -> dict:
    """Currency check. Returns dict with status: current|stale|missing."""
    try:
        doc = read_projection(out_path)
    except FileNotFoundError:
        return {"status": "missing", "projection": out_path}
    except json.JSONDecodeError as e:
        return {"status": "corrupt", "projection": out_path, "error": str(e)}
    tip_hash, tip_n = ledger_tip(ledger_path)
    meta = doc.get("_meta", {})
    if meta.get("ledger_hash") == tip_hash:
        return {"status": "current", "ledger_hash": tip_hash,
                "ledger_records": tip_n,
                "projection_records": meta.get("ledger_records")}
    return {"status": "stale", "ledger_hash": tip_hash,
            "ledger_records": tip_n,
            "projection_hash": meta.get("ledger_hash"),
            "projection_records": meta.get("ledger_records")}


# ----------------------------------------------------------------------- CLI
def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="RFC 6902 projection of the proof ledger")
    sub = ap.add_subparsers(dest="cmd", required=True)

    b = sub.add_parser("build", help="replay ledger into the projection")
    b.add_argument("--ledger", default="ledger.jsonl")
    b.add_argument("--out", default="projection.json")
    b.add_argument("--dump-patches", default=None,
                   help="write derived patch ops as JSONL for audit")

    c = sub.add_parser("check", help="check projection currency vs ledger tip")
    c.add_argument("--ledger", default="ledger.jsonl")
    c.add_argument("--out", default="projection.json")

    args = ap.parse_args(argv)
    if args.cmd == "build":
        records = read_ledger(args.ledger)
        doc, patch_log = replay(records)
        if args.dump_patches:
            with open(args.dump_patches, "w", encoding="utf-8") as f:
                for i, ops in enumerate(patch_log):
                    f.write(json.dumps({"record": i, "ops": ops},
                                       ensure_ascii=False) + "\n")
        atomic_write_json(args.out, doc)
        # Hardened (wave-38): tail records without "hash" (or an empty
        # ledger) leave ledger_hash None; the Rust oracle (pl project)
        # prints an empty tip instead of crashing — match it.
        tip = doc['_meta']['ledger_hash'] or ""
        print(f"built {args.out}: {len(records)} records, "
              f"tip {tip[:12]}")
        return 0
    if args.cmd == "check":
        res = check(args.ledger, args.out)
        print(json.dumps(res, indent=1))
        return {"current": 0, "stale": 3, "missing": 3, "corrupt": 3}[res["status"]]
    return 1


if __name__ == "__main__":
    sys.exit(main())
