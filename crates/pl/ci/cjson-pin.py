#!/usr/bin/env python3
"""cjson-pin.py — ADR-CANON-JSON-CONSOLIDATION option C CI pin.

Fails loudly on ANY byte-level divergence among the three canonical-JSON
implementations:
  1. canon::cjson  (Rust, ~/workspace/canon)
  2. pl::canon     (Rust, ~/workspace/proof-ledger/rs)
  3. compute/envelope.py::canonical (Python)

Step 1 runs the committed Rust differential probe (canon vs pl).
Step 2 compares Python canonical() against pl::canon byte-for-byte over
the same object-top-level vectors (the cross-language contract surface —
records are always objects; Python canonical() does NOT reject non-object
top-levels, a documented asymmetry, so non-object cases are excluded here
and covered by step 1's both-reject parity).

Exit 0 = all agree. Exit 1 = divergence (with the offending case printed).
"""
import json
import os
import subprocess
import sys
from pathlib import Path

RS = Path("/home/hatch/workspace/proof-ledger/rs")
PIN = RS / "probe-cjson-pin"
BIN = PIN / "target" / "release"

# Object-top-level vectors: JSON text lines (identical bytes fed to both).
# These are inside the i64 interop contract: byte-identity is REQUIRED.
PARITY_VECTORS = [
    r'{}',
    r'{"z":1,"a":{"y":2,"b":3}}',
    r'{"é": "héllo", "中": "文"}',
    r'{"k": "a\nb\tcd\"e\\f"}',
    r'{"a":[1,2,3],"b":{"c":true}}',
    r'{"max": 9223372036854775807, "min": -9223372036854775808}',
    r'{"x": 1.5}',
    r'{"x": -0.0}',
    r'{"x": 1e3}',
    r'{"a": [1, 2.5, 3]}',
    r'{"n": null, "t": true, "f": false}',
    r'{"a": []}',
    r'{"a":{"b":{"c":{"d":[1,{"e":2}]}}}}',
    r'{"": 1}',
    r'{"b":1,"a":2,"aa":3,"B":4}',
    r'{"s": "\"\\\b\f\n\r\t"}',
    r'{"nested_empty": {}, "arr": [[], [{}]]}',
    r'{"unicode_sort": {"z":1, "ä":2, "a":3}}',
]

# Known contract divergences (NOT drift): asserted exactly as documented.
# If the case stops diverging, the pin FAILS with "stale known-divergence"
# so the entry gets removed — the list can never go silently stale.
# Format: (case_name_substring, note)
# (empty as of 2026-10-09: XIMPL-2 closed by wave-34 canon::cjson alignment)
KNOWN_DIVERGENCES: list = []


def main() -> int:
    env = dict(os.environ)
    env.setdefault("TMPDIR", "/home/hatch/workspace/scratch/tmp")
    env["PATH"] = os.path.expanduser("~/.cargo/bin") + ":" + env.get("PATH", "")

    # --- step 1: Rust/Rust differential ---
    r = subprocess.run(
        ["cargo", "build", "--release", "--bins"],
        cwd=PIN, env=env, capture_output=True, text=True,
    )
    if r.returncode != 0:
        print("cjson-pin FAIL: cargo build failed\n" + r.stderr[-2000:])
        return 1
    r = subprocess.run([str(BIN / "cjson-diff")], capture_output=True, text=True, env=env)
    diff_lines = r.stdout.splitlines()
    total_line = next((l for l in reversed(diff_lines) if l.startswith("=== TOTAL")), "")
    print(total_line or "(no output)")
    diverged = [l for l in diff_lines if l.startswith("[DIVERGE]") or l.startswith("[hash][DIVERGE]")]
    unknown, known, stale = [], [], []
    for d in diverged:
        match = next((k for (k, _) in KNOWN_DIVERGENCES if k in d), None)
        if match:
            known.append((d, match))
        else:
            unknown.append(d)
    for k, note in KNOWN_DIVERGENCES:
        if not any(k in d for d in diverged):
            stale.append((k, note))
    for d, k in known:
        print(f"KNOWN-PENDING [{k}]: {d}")
    if stale:
        for k, note in stale:
            print(f"cjson-pin FAIL: stale known-divergence entry [{k}] no longer diverges — remove it.\n  note: {note}")
        return 1
    if unknown:
        print("cjson-pin FAIL: canon::cjson vs pl::canon DIVERGED (unknown)")
        print("\n".join(unknown))
        return 1
    if r.returncode != 0 and not diverged:
        print("cjson-pin FAIL: cjson-diff errored\n" + r.stderr[-2000:])
        return 1

    # --- step 2: Python vs Rust (pl::canon) ---
    sys.path.insert(0, "/home/hatch/workspace/compute")
    import envelope as py_env

    all_vectors = list(PARITY_VECTORS)
    rust = subprocess.run(
        [str(BIN / "cjson-emit")],
        input="\n".join(all_vectors) + "\n",
        capture_output=True, text=True, env=env,
    )
    rust_lines = rust.stdout.splitlines()
    if len(rust_lines) != len(all_vectors):
        print(f"cjson-pin FAIL: cjson-emit returned {len(rust_lines)} lines for {len(all_vectors)} vectors")
        return 1

    bad = 0
    for text, rline in zip(all_vectors, rust_lines):
        try:
            py_out = f"OK {py_env.canonical(json.loads(text))}"
        except Exception:
            py_out = "ERR"
        if py_out != rline:
            bad += 1
            print(f"DIVERGE vector={text!r} (want byte-identical)\n  python: {py_out}\n  rust:   {rline}")
    if bad:
        print(f"cjson-pin FAIL: {bad}/{len(all_vectors)} Python-vs-Rust vectors diverged")
        return 1

    strict = sum(1 for l in diff_lines if l.startswith("[AGREE]") or l.startswith("[hash][AGREE]"))
    print(f"cjson-pin PASS: canon==pl on {strict} strict cases "
          f"(+{len(known)} known-pending XIMPL-2); "
          f"python==pl byte-identical on {len(PARITY_VECTORS)} parity vectors")
    return 0


if __name__ == "__main__":
    sys.exit(main())
