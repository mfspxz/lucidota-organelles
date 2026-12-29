#!/usr/bin/env python3
"""Generated README counts for organelles. Deterministic, offline, stdlib only.

Usage:
  scripts/readme_counts.py           # print generated block
  scripts/readme_counts.py --write   # regenerate block in README.md
  scripts/readme_counts.py --check   # exit 1 if README block != tree (negative control)

Counts are static facts about the tree: workspace crates, ref-* crates,
#[test] attributes. Attribute count is NOT a pass count; a pass count may
only be stated with a run receipt (sha + date), never generated here.
"""
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
BEGIN = "<!-- BEGIN GENERATED COUNTS (scripts/readme_counts.py --write) -->"
END = "<!-- END GENERATED COUNTS -->"


def counts() -> dict:
    crates = sorted(p.name for p in (ROOT / "crates").iterdir() if p.is_dir())
    tests = 0
    for rs in (ROOT / "crates").rglob("*.rs"):
        tests += rs.read_text(errors="replace").count("#[test]")
    try:
        head = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=ROOT, capture_output=True, text=True, check=True,
        ).stdout.strip()
    except Exception:
        head = "unknown"
    return {
        "crates": len(crates),
        "ref_crates": sum(1 for c in crates if c.startswith("ref-")),
        "test_attrs": tests,
        "head": head,
    }


def block(c: dict) -> str:
    return "\n".join([
        BEGIN,
        f"Generated from the tree at HEAD `{c['head']}` by "
        "`scripts/readme_counts.py --write`; `--check` fails if stale.",
        "",
        "| Metric | Count |",
        "|---|---|",
        f"| Workspace crates (`crates/`) | {c['crates']} |",
        f"| `ref-*` crates | {c['ref_crates']} |",
        f"| `#[test]` attributes (static count, not a pass count) | {c['test_attrs']} |",
        "",
        "CI: `.github/workflows/ci.yml` (fmt, clippy `-D warnings`, workspace "
        "tests) and `pow-gate.yml` (spine crates). A passed-test number is "
        "only quoted with a run receipt naming sha and date.",
        END,
    ])


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "--print"
    gen = block(counts())
    readme = ROOT / "README.md"
    text = readme.read_text()
    if mode == "--print":
        print(gen)
        return 0
    if BEGIN not in text or END not in text:
        print("README.md: generated-counts markers missing", file=sys.stderr)
        return 1
    start = text.index(BEGIN)
    stop = text.index(END) + len(END)
    if mode == "--check":
        # HEAD sha moves every commit; compare counts, not the sha line.
        strip = lambda s: re.sub(r"HEAD `[0-9a-f]+`", "HEAD `X`", s)
        if strip(text[start:stop]) != strip(gen):
            print("README.md counts stale; run scripts/readme_counts.py --write",
                  file=sys.stderr)
            return 1
        print("README counts match tree")
        return 0
    if mode == "--write":
        readme.write_text(text[:start] + gen + text[stop:])
        print(gen)
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
