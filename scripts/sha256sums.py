#!/usr/bin/env python3
"""SHA256SUMS for the organelles release tree. Deterministic, offline, stdlib only.

Usage:
  scripts/sha256sums.py            # write ./SHA256SUMS over git-tracked files
  scripts/sha256sums.py --check    # verify ./SHA256SUMS against the tree
  scripts/sha256sums.py --stdout   # print sums, write nothing

Scope is `git ls-files` (tracked files only): target/, untracked scratch and
SHA256SUMS itself are excluded by construction. Output is sorted by path in
`sha256sum -c` format, so the standard tool verifies it too.

Fail-closed: generation refuses a dirty tree (a seal over uncommitted bytes
would not match the frozen HEAD it claims to seal). --allow-dirty exists for
local iteration only and says so on stderr; never seal a release with it.
"""
import hashlib
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "SHA256SUMS"


def git(*args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout


def tracked() -> list[str]:
    return sorted(
        p for p in git("ls-files", "-z").split("\0") if p and p != "SHA256SUMS"
    )


def digest(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def sums() -> str:
    return "".join(f"{digest(ROOT / p)}  {p}\n" for p in tracked())


def main() -> int:
    args = sys.argv[1:]
    mode = next((a for a in args if a in ("--check", "--stdout")), "--write")
    if mode == "--check":
        if not OUT.exists():
            print("UNKNOWN: no SHA256SUMS at repo root", file=sys.stderr)
            return 1
        expected = {}
        for line in OUT.read_text().splitlines():
            if line.strip():
                sha, _, path = line.partition("  ")
                expected[path] = sha
        actual = {p: digest(ROOT / p) for p in tracked()}
        bad = [p for p in sorted(set(expected) | set(actual))
               if expected.get(p) != actual.get(p)]
        for p in bad:
            kind = ("missing-or-untracked" if p not in actual else
                    "unsealed" if p not in expected else "drifted")
            print(f"FAIL {kind}: {p}", file=sys.stderr)
        if bad:
            return 1
        print(f"SHA256SUMS OK: {len(actual)} tracked files verified")
        return 0
    dirty = git("status", "--porcelain=v1").strip()
    # SHA256SUMS itself may be untracked/modified during generation; it is
    # the output, not an input, so it does not count as dirt.
    dirty = "\n".join(
        l for l in dirty.splitlines() if not l.endswith(" SHA256SUMS"))
    if dirty and "--allow-dirty" not in args:
        print("FAIL_CLOSED: dirty tree; seal only a frozen HEAD "
              "(--allow-dirty for local iteration only)", file=sys.stderr)
        print(dirty, file=sys.stderr)
        return 1
    if dirty:
        print("WARNING: --allow-dirty seal does not match HEAD",
              file=sys.stderr)
    text = sums()
    if mode == "--stdout":
        sys.stdout.write(text)
    else:
        OUT.write_text(text)
        print(f"wrote SHA256SUMS: {text.count(chr(10))} tracked files "
              f"at HEAD {git('rev-parse', '--short', 'HEAD').strip()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
