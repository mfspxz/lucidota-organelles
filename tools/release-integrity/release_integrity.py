#!/usr/bin/env python3
"""release-integrity — deterministic SBOM + build manifest for the composed build.

Wave-4 item 4.7 / harvest H-16. Closes register findings S02 (signed build
manifest), S03 (wsign release manifest), S04 (SBOM generation — NOT FOUND over
all estate read ground before this tool).

Design (Ordinary Rust Test outcome, recorded in the wave-4 report):
  - No Rust crate in the estate parses Cargo.lock + emits SPDX/CycloneDX, and
    the generator needs no estate runtime: it is a build-time, offline tool.
  - Python 3.11+ stdlib only (tomllib, json, hashlib, tarfile): zero new
    third-party dependencies, no network, deterministic by construction.
  - `cargo metadata` was rejected as the data source: with --locked it refuses
    the shipped full-workspace lockfile under the pruned manifest, and without
    --locked it REWRITES the lockfile. Cargo.lock files are parsed directly;
    they are the authoritative closure (H-16 acceptance: SBOM package set ==
    Cargo.lock closure).

Outputs (all byte-deterministic for a fixed input tree):
  sbom.spdx.json          SPDX 2.3 JSON
  sbom.cyclonedx.json     CycloneDX 1.6 JSON
  build-manifest.json     per-file SHA-256 manifest, PL Canonical JSON v1
                          byte discipline (UTF-8, keys sorted, compact
                          separators, integers only — cf. proof-ledger
                          rs/src/canon.rs)
  build-manifest.json.sha256  sidecar: sha256 of the manifest bytes
  generation-receipt.json counts/provenance (NOT part of the deterministic
                          set; the only file allowed to carry a timestamp)

Licenses come from crate metadata only (tree manifests for path crates,
the local cargo registry cache for registry crates). Where metadata is
silent the license is NOASSERTION — never guessed.

Signing is deliberately NOT done here: the manifest is signed by the
operator with the estate wsig1 key (see report for the exact step).
"""

import argparse
import hashlib
import json
import os
import re
import sys
import tarfile
import tomllib
from pathlib import Path

TOOL_ID = "lucidota-release-integrity"
TOOL_VERSION = "1.0.0"
MANIFEST_SCHEMA = "lucidota-build-manifest-v1"
NOASSERTION = "NOASSERTION"

# Cargo.lock files that constitute the composed build's workspaces, relative
# to the tree root. Two locks present in the packaged tree are excluded by
# name: proof-ledger/rs/probe-cjson-pin (a canonical-JSON probe fixture, not
# a build workspace) and sun-eater/integration/scratch/** (mutation-test
# scratch, evidence rather than shipped build source). Both exclusions are
# named in the wave-4 report; every file in the tree is still covered by
# the build manifest regardless.
INCLUDE_LOCKS = [
    "organelles/Cargo.lock",
    "kernel-bench/graphapp/Cargo.lock",
    "manualforge/Cargo.lock",
    "manualforge/kernel-proof/Cargo.lock",
    "proof-ledger/rs/Cargo.lock",
    "capability-registry/Cargo.lock",
]

REGISTRY_SOURCE_PREFIX = "registry+"


# --------------------------------------------------------------------------
# Canonical JSON (PL Canonical JSON v1 byte discipline)
# --------------------------------------------------------------------------

def canonical_bytes(obj) -> bytes:
    """UTF-8, keys sorted (code-point order == UTF-8 byte order), compact
    separators, no floats permitted in our schemas."""
    def check(v):
        if isinstance(v, float):
            raise ValueError("canonical: floats are not permitted")
        if isinstance(v, dict):
            for x in v.values():
                check(x)
        elif isinstance(v, list):
            for x in v:
                check(x)
    check(obj)
    return json.dumps(obj, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False).encode("utf-8")


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# --------------------------------------------------------------------------
# Cargo.lock / Cargo.toml handling
# --------------------------------------------------------------------------

def parse_lock(path: Path):
    with open(path, "rb") as f:
        data = tomllib.load(f)
    return data.get("package", [])


_DEP_RE = re.compile(r"^(?P<name>\S+)(?:\s+(?P<version>\S+))?"
                     r"(?:\s+\((?P<source>[^)]+)\))?$")


def parse_dep_string(s: str):
    m = _DEP_RE.match(s.strip())
    if not m:
        return None
    return (m.group("name"), m.group("version"), m.group("source"))


def load_toml(path: Path):
    try:
        with open(path, "rb") as f:
            return tomllib.load(f)
    except Exception:
        return None


def build_manifest_index(tree: Path):
    """(name, version) -> (manifest_path, parsed_toml) for every Cargo.toml
    in the tree, plus a dir -> workspace-package-license map for resolving
    `license.workspace = true`."""
    index = {}
    for toml_path in sorted(tree.rglob("Cargo.toml")):
        parsed = load_toml(toml_path)
        if not parsed:
            continue
        pkg = parsed.get("package")
        if pkg and "name" in pkg and "version" in pkg:
            ver = pkg["version"]
            if isinstance(ver, dict):  # version.workspace = true
                ver = None
            index.setdefault((pkg["name"], ver), (toml_path, parsed))
    return index


def workspace_license_for(tree: Path, manifest_path: Path, parsed):
    """Resolve [workspace.package] license by walking up from the manifest's
    directory to the tree root; the nearest workspace root wins."""
    d = manifest_path.parent
    while True:
        cand = d / "Cargo.toml"
        if cand.is_file():
            p = load_toml(cand)
            if p:
                lic = p.get("workspace", {}).get("package", {}).get("license")
                if isinstance(lic, str):
                    return lic
        if d == tree or d.parent == d:
            return None
        d = d.parent


def manifest_license(tree: Path, manifest_path: Path, parsed):
    """Return (license_expression_or_None, license_file_or_None)."""
    pkg = parsed.get("package", {})
    lic = pkg.get("license")
    if isinstance(lic, str) and lic.strip():
        return lic.strip(), None
    if isinstance(lic, dict) and lic.get("workspace") is True:
        return workspace_license_for(tree, manifest_path, parsed), \
            pkg.get("license-file") or pkg.get("license_file")
    lf = pkg.get("license-file") or pkg.get("license_file")
    if isinstance(lf, str):
        return None, lf
    return None, None


def registry_license(name: str, version: str, registry_src: Path,
                     registry_cache: Path):
    """License for a registry crate from the local cargo registry cache.
    Returns (expression_or_None, license_file_or_None, found_bool)."""
    if registry_src.is_dir():
        for host_dir in sorted(registry_src.iterdir()):
            cand = host_dir / f"{name}-{version}" / "Cargo.toml"
            if cand.is_file():
                parsed = load_toml(cand)
                if parsed:
                    pkg = parsed.get("package", {})
                    lic = pkg.get("license")
                    if isinstance(lic, str) and lic.strip():
                        return lic.strip(), None, True
                    lf = pkg.get("license-file") or pkg.get("license_file")
                    return None, (lf if isinstance(lf, str) else None), True
    if registry_cache.is_dir():
        for host_dir in sorted(registry_cache.iterdir()):
            crate_file = host_dir / f"{name}-{version}.crate"
            if crate_file.is_file():
                try:
                    with tarfile.open(crate_file, "r:gz") as tf:
                        for member in tf.getmembers():
                            if member.name.endswith("/Cargo.toml.orig") or \
                               member.name == f"{name}-{version}/Cargo.toml":
                                raw = tf.extractfile(member).read()
                                parsed = tomllib.loads(raw.decode("utf-8"))
                                pkg = parsed.get("package", {})
                                lic = pkg.get("license")
                                if isinstance(lic, str) and lic.strip():
                                    return lic.strip(), None, True
                                lf = pkg.get("license-file") or \
                                    pkg.get("license_file")
                                return None, (lf if isinstance(lf, str)
                                              else None), True
                except Exception:
                    pass
    return None, None, False


# --------------------------------------------------------------------------
# Component collection (the Cargo.lock closure)
# --------------------------------------------------------------------------

def component_key(name, version, source):
    return (name, version, source or "path")


def collect_components(tree: Path, registry_src: Path, registry_cache: Path):
    manifest_index = build_manifest_index(tree)
    components = {}   # key -> dict
    edges = set()     # (from_key, to_key)
    unresolved = []   # dep strings that did not resolve within their lock

    for lock_rel in INCLUDE_LOCKS:
        lock_path = tree / lock_rel
        if not lock_path.is_file():
            raise SystemExit(f"required lockfile missing: {lock_rel}")
        packages = parse_lock(lock_path)
        by_key = {}
        for p in packages:
            key = component_key(p["name"], str(p["version"]), p.get("source"))
            by_key[key] = p
            comp = components.setdefault(key, {
                "name": p["name"], "version": str(p["version"]),
                "source": p.get("source"),
                "checksum": p.get("checksum"),
                "scopes": [],
            })
            if lock_rel not in comp["scopes"]:
                comp["scopes"].append(lock_rel)
            if comp["checksum"] is None and p.get("checksum"):
                comp["checksum"] = p["checksum"]
        # Resolve this lock's dependency edges within the lock itself.
        for p in packages:
            frm = component_key(p["name"], str(p["version"]), p.get("source"))
            for dep in p.get("dependencies", []) or []:
                parsed = parse_dep_string(dep)
                if parsed is None:
                    unresolved.append(f"{lock_rel}: {dep!r}")
                    continue
                dname, dver, dsrc = parsed
                cands = [k for k in by_key
                         if k[0] == dname
                         and (dver is None or k[1] == dver)
                         and (dsrc is None or (k[2] or "path") == dsrc
                              or k[2] == dsrc)]
                if len(cands) == 1:
                    if cands[0] != frm:
                        edges.add((frm, cands[0]))
                elif len(cands) == 0:
                    unresolved.append(f"{lock_rel}: {dep!r}")
                else:
                    # Multiple versions of one name and an unqualified dep:
                    # lock semantics make this unreachable in practice; if it
                    # ever occurs, record it rather than guessing an edge.
                    unresolved.append(f"{lock_rel}: ambiguous {dep!r}")

    # License resolution.
    for key, comp in components.items():
        expr, lf, origin = None, None, "none"
        if comp["source"] is None:
            hit = manifest_index.get((comp["name"], comp["version"]))
            if hit is None:  # version inherited from a workspace root
                hit = manifest_index.get((comp["name"], None))
            if hit is not None:
                expr, lf = manifest_license(tree, hit[0], hit[1])
                origin = "tree-manifest" if (expr or lf) else "none"
        elif comp["source"].startswith(REGISTRY_SOURCE_PREFIX):
            expr, lf, found = registry_license(comp["name"], comp["version"],
                                               registry_src, registry_cache)
            origin = "registry-cache" if found else "none"
        comp["license"] = expr
        comp["license_file"] = lf
        comp["license_origin"] = origin

    return components, edges, unresolved


# --------------------------------------------------------------------------
# SBOM emission
# --------------------------------------------------------------------------

_SAN_RE = re.compile(r"[^A-Za-z0-9.\-]+")


def comp_ref(comp) -> str:
    base = _SAN_RE.sub("-", f"{comp['name']}-{comp['version']}")
    if comp["source"] is None:
        return base + "-path"
    return base


def spdx_ref(comp) -> str:
    return "SPDXRef-Package-" + comp_ref(comp)


def cdx_ref(comp) -> str:
    if comp["source"] is not None and \
            comp["source"].startswith(REGISTRY_SOURCE_PREFIX):
        return f"pkg:cargo/{comp['name']}@{comp['version']}"
    return f"local:cargo/{comp['name']}@{comp['version']}"


def build_spdx(tree_name: str, components, edges):
    pkgs = []
    for key in sorted(components, key=lambda k: (components[k]["name"],
                                                 components[k]["version"],
                                                 k[2])):
        comp = components[key]
        lic = comp["license"] or NOASSERTION
        pkg = {
            "SPDXID": spdx_ref(comp),
            "name": comp["name"],
            "versionInfo": comp["version"],
            "downloadLocation": (
                f"https://crates.io/api/v1/crates/{comp['name']}/"
                f"{comp['version']}/download"
                if comp["source"] else NOASSERTION),
            "filesAnalyzed": False,
            "licenseConcluded": lic,
            "licenseDeclared": lic,
            "copyrightText": NOASSERTION,
        }
        if comp["source"] and comp["source"].startswith(REGISTRY_SOURCE_PREFIX):
            pkg["externalRefs"] = [{
                "referenceCategory": "PACKAGE-MANAGER",
                "referenceType": "purl",
                "referenceLocator": f"pkg:cargo/{comp['name']}@{comp['version']}",
            }]
            if comp["checksum"]:
                pkg["checksums"] = [{
                    "algorithm": "SHA256",
                    "checksumValue": comp["checksum"],
                }]
        pkgs.append(pkg)
    rels = []
    for key, comp in components.items():
        if comp["source"] is None:
            rels.append({
                "spdxElementId": "SPDXRef-DOCUMENT",
                "relationshipType": "DESCRIBES",
                "relatedSpdxElement": spdx_ref(comp),
            })
    for frm, to in edges:
        rels.append({
            "spdxElementId": spdx_ref(components[frm]),
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": spdx_ref(components[to]),
        })
    rels.sort(key=lambda r: (r["spdxElementId"], r["relatedSpdxElement"],
                             r["relationshipType"]))
    return {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": f"lucidota-composed-build-{tree_name}",
        "documentNamespace":
            f"https://lucidota.invalid/sbom/{tree_name}/{TOOL_VERSION}",
        "creationInfo": {
            # Fixed epoch: the SBOM is a pure function of the tree. Real
            # generation time lives in generation-receipt.json, outside the
            # hashed artifacts.
            "created": "1970-01-01T00:00:00Z",
            "creators": [f"Tool: {TOOL_ID}-{TOOL_VERSION}"],
        },
        "packages": pkgs,
        "relationships": rels,
    }


def cdx_licenses(comp):
    lic = comp["license"]
    if not lic:
        return [{"license": {"name": NOASSERTION}}]
    if re.fullmatch(r"[A-Za-z0-9.+-]+", lic) and \
            not lic.startswith("LicenseRef-"):
        return [{"license": {"id": lic}}]
    if lic.startswith("LicenseRef-") and " " not in lic:
        return [{"license": {"name": lic}}]
    return [{"expression": lic}]


def build_cyclonedx(tree_name: str, components, edges):
    comps = []
    for key in sorted(components, key=lambda k: (components[k]["name"],
                                                 components[k]["version"],
                                                 k[2])):
        comp = components[key]
        c = {
            "type": "library",
            "bom-ref": cdx_ref(comp),
            "name": comp["name"],
            "version": comp["version"],
            "licenses": cdx_licenses(comp),
        }
        if comp["source"] and comp["source"].startswith(REGISTRY_SOURCE_PREFIX):
            c["purl"] = f"pkg:cargo/{comp['name']}@{comp['version']}"
            if comp["checksum"]:
                c["hashes"] = [{"alg": "SHA-256", "content": comp["checksum"]}]
        comps.append(c)
    root_ref = f"root:lucidota-composed-build@{tree_name}"
    dep_map = {cdx_ref(components[k]): set() for k in components}
    for frm, to in edges:
        dep_map[cdx_ref(components[frm])].add(cdx_ref(components[to]))
    deps = [{"ref": root_ref,
             "dependsOn": sorted(cdx_ref(c) for c in components.values()
                                 if c["source"] is None)}]
    for ref in sorted(dep_map):
        entry = {"ref": ref}
        if dep_map[ref]:
            entry["dependsOn"] = sorted(dep_map[ref])
        deps.append(entry)
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "tools": [{"name": TOOL_ID, "version": TOOL_VERSION}],
            "component": {
                "type": "application",
                "bom-ref": root_ref,
                "name": "lucidota-composed-build",
                "version": tree_name,
            },
        },
        "components": comps,
        "dependencies": deps,
    }


# --------------------------------------------------------------------------
# Build manifest
# --------------------------------------------------------------------------

def walk_tree(tree: Path):
    entries = []
    for path in tree.rglob("*"):
        if path.is_file() and not path.is_symlink():
            rel = path.relative_to(tree).as_posix()
            entries.append({
                "path": rel,
                "sha256": sha256_file(path),
                "size": path.stat().st_size,
            })
    entries.sort(key=lambda e: e["path"])
    return entries


def build_manifest(tree: Path, tree_name: str):
    files = walk_tree(tree)
    return {
        "schema": MANIFEST_SCHEMA,
        "tree": tree_name,
        "file_count": len(files),
        "total_bytes": sum(e["size"] for e in files),
        "files": files,
    }


def verify_manifest(tree: Path, manifest_path: Path):
    """Returns (ok, first_problem_or_None, checked_count). Comparison walks
    the sorted union of paths so the FIRST problem in path order is named:
    drifted (hash/size differ), missing (in manifest, absent on disk), or
    added (on disk, absent from manifest)."""
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    expected = {e["path"]: e for e in manifest["files"]}
    actual = {e["path"]: e for e in walk_tree(tree)}
    for path in sorted(set(expected) | set(actual)):
        if path not in actual:
            return False, f"missing {path}", len(actual)
        if path not in expected:
            return False, f"added {path}", len(actual)
        a, e = actual[path], expected[path]
        if a["sha256"] != e["sha256"] or a["size"] != e["size"]:
            return False, f"drifted {path}", len(actual)
    return True, None, len(actual)


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------

def default_registry_dirs():
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    src = Path(os.environ.get("RELEASE_INTEGRITY_REGISTRY_SRC",
                             cargo_home / "registry" / "src"))
    cache = cargo_home / "registry" / "cache"
    return src, cache


def cmd_generate(args):
    tree = Path(args.tree).resolve()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    tree_name = tree.name
    registry_src, registry_cache = default_registry_dirs()

    components, edges, unresolved = collect_components(
        tree, registry_src, registry_cache)
    spdx = build_spdx(tree_name, components, edges)
    cdx = build_cyclonedx(tree_name, components, edges)
    manifest = build_manifest(tree, tree_name)

    spdx_bytes = canonical_bytes(spdx)
    cdx_bytes = canonical_bytes(cdx)
    manifest_bytes = canonical_bytes(manifest)
    (out / "sbom.spdx.json").write_bytes(spdx_bytes)
    (out / "sbom.cyclonedx.json").write_bytes(cdx_bytes)
    (out / "build-manifest.json").write_bytes(manifest_bytes)
    manifest_sha = sha256_hex(manifest_bytes)
    (out / "build-manifest.json.sha256").write_text(
        f"{manifest_sha}  build-manifest.json\n", encoding="utf-8")

    licensed = sum(1 for c in components.values() if c["license"])
    license_file_only = sum(1 for c in components.values()
                            if not c["license"] and c["license_file"])
    receipt = {
        "tool": f"{TOOL_ID}-{TOOL_VERSION}",
        "tree": str(tree),
        "locks": INCLUDE_LOCKS,
        "components": len(components),
        "dependency_edges": len(edges),
        "unresolved_dependencies": unresolved,
        "license": {
            "with_expression": licensed,
            "noassertion": len(components) - licensed,
            "of_which_license_file_only": license_file_only,
        },
        "manifest": {
            "files": manifest["file_count"],
            "total_bytes": manifest["total_bytes"],
            "sha256": manifest_sha,
        },
        "artifacts": {
            "sbom.spdx.json": sha256_hex(spdx_bytes),
            "sbom.cyclonedx.json": sha256_hex(cdx_bytes),
            "build-manifest.json": manifest_sha,
        },
    }
    if args.receipt_time:
        receipt["generated_at"] = args.receipt_time
    (out / "generation-receipt.json").write_bytes(canonical_bytes(receipt))
    print(f"components={len(components)} licensed={licensed} "
          f"noassertion={len(components) - licensed} "
          f"manifest_files={manifest['file_count']} "
          f"manifest_sha256={manifest_sha}")
    return 0


def cmd_verify(args):
    tree = Path(args.tree).resolve()
    ok, problem, count = verify_manifest(tree, Path(args.manifest))
    if ok:
        print(f"PASS {count} files verified against {args.manifest}")
        return 0
    print(f"FAIL {problem}")
    return 1


def main(argv=None):
    ap = argparse.ArgumentParser(prog="release-integrity")
    sub = ap.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("generate")
    g.add_argument("--tree", required=True)
    g.add_argument("--out", required=True)
    g.add_argument("--receipt-time", default=None,
                   help="timestamp recorded in generation-receipt.json only "
                        "(never inside the hashed artifacts)")
    g.set_defaults(fn=cmd_generate)
    v = sub.add_parser("verify")
    v.add_argument("--tree", required=True)
    v.add_argument("--manifest", required=True)
    v.set_defaults(fn=cmd_verify)
    args = ap.parse_args(argv)
    return args.fn(args)


if __name__ == "__main__":
    sys.exit(main())
