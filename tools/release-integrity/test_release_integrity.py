#!/usr/bin/env python3
"""Unit tests for release_integrity (stdlib unittest)."""
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import release_integrity as ri


class CanonicalTests(unittest.TestCase):
    def test_sorted_compact_utf8(self):
        data = {"z": 1, "a": {"y": 2, "b": 3}, "s": "héllo"}
        self.assertEqual(
            ri.canonical_bytes(data),
            '{"a":{"b":3,"y":2},"s":"héllo","z":1}'.encode("utf-8"))

    def test_float_rejected(self):
        with self.assertRaises(ValueError):
            ri.canonical_bytes({"x": 1.5})

    def test_fixed_point(self):
        data = {"b": [1, {"d": True, "c": "x"}], "a": -42}
        once = ri.canonical_bytes(data)
        twice = ri.canonical_bytes(json.loads(once))
        self.assertEqual(once, twice)


class DepStringTests(unittest.TestCase):
    def test_plain(self):
        self.assertEqual(ri.parse_dep_string("serde"),
                         ("serde", None, None))

    def test_versioned(self):
        self.assertEqual(ri.parse_dep_string("serde 1.0.151"),
                         ("serde", "1.0.151", None))

    def test_sourced(self):
        self.assertEqual(
            ri.parse_dep_string(
                "regex 1.12.2 (registry+https://github.com/rust-lang/"
                "crates.io-index)"),
            ("regex", "1.12.2",
             "registry+https://github.com/rust-lang/crates.io-index"))


class LicenseTests(unittest.TestCase):
    def test_workspace_inheritance(self):
        with tempfile.TemporaryDirectory() as td:
            tree = Path(td)
            (tree / "Cargo.toml").write_text(
                '[workspace]\nmembers=["crates/a"]\n'
                '[workspace.package]\nlicense="MIT"\n')
            sub = tree / "crates" / "a"
            sub.mkdir(parents=True)
            (sub / "Cargo.toml").write_text(
                '[package]\nname="a"\nversion="0.1.0"\n'
                'license.workspace=true\n')
            parsed = ri.load_toml(sub / "Cargo.toml")
            expr, lf = ri.manifest_license(tree, sub / "Cargo.toml", parsed)
            self.assertEqual(expr, "MIT")
            self.assertIsNone(lf)

    def test_silent_manifest_is_noassertion(self):
        with tempfile.TemporaryDirectory() as td:
            tree = Path(td)
            (tree / "Cargo.toml").write_text(
                '[package]\nname="x"\nversion="0.1.0"\n')
            parsed = ri.load_toml(tree / "Cargo.toml")
            expr, lf = ri.manifest_license(tree, tree / "Cargo.toml", parsed)
            self.assertIsNone(expr)
            self.assertIsNone(lf)

    def test_registry_license_from_src_cache(self):
        with tempfile.TemporaryDirectory() as td:
            src = Path(td) / "index.crates.io-test"
            pkg = src / "demo-1.2.3"
            pkg.mkdir(parents=True)
            (pkg / "Cargo.toml").write_text(
                '[package]\nname="demo"\nversion="1.2.3"\n'
                'license="MIT OR Apache-2.0"\n')
            expr, lf, found = ri.registry_license(
                "demo", "1.2.3", Path(td), Path(td) / "nope")
            self.assertTrue(found)
            self.assertEqual(expr, "MIT OR Apache-2.0")


class ManifestVerifyTests(unittest.TestCase):
    def _make_tree(self, td):
        tree = Path(td) / "tree"
        tree.mkdir()
        (tree / "a.txt").write_bytes(b"alpha")
        (tree / "sub").mkdir()
        (tree / "sub" / "b.rs").write_bytes(b"fn main() {}")
        return tree

    def test_pristine_passes(self):
        with tempfile.TemporaryDirectory() as td:
            tree = self._make_tree(td)
            m = ri.build_manifest(tree, "t")
            mp = Path(td) / "m.json"
            mp.write_bytes(ri.canonical_bytes(m))
            ok, problem, n = ri.verify_manifest(tree, mp)
            self.assertTrue(ok, problem)
            self.assertEqual(n, 2)

    def test_drift_named(self):
        with tempfile.TemporaryDirectory() as td:
            tree = self._make_tree(td)
            m = ri.build_manifest(tree, "t")
            mp = Path(td) / "m.json"
            mp.write_bytes(ri.canonical_bytes(m))
            (tree / "a.txt").write_bytes(b"alphX")
            ok, problem, _ = ri.verify_manifest(tree, mp)
            self.assertFalse(ok)
            self.assertEqual(problem, "drifted a.txt")

    def test_missing_and_added_named(self):
        with tempfile.TemporaryDirectory() as td:
            tree = self._make_tree(td)
            m = ri.build_manifest(tree, "t")
            mp = Path(td) / "m.json"
            mp.write_bytes(ri.canonical_bytes(m))
            (tree / "sub" / "b.rs").unlink()
            ok, problem, _ = ri.verify_manifest(tree, mp)
            self.assertFalse(ok)
            self.assertEqual(problem, "missing sub/b.rs")
            (tree / "sub" / "b.rs").write_bytes(b"fn main() {}")
            (tree / "c.txt").write_bytes(b"new")
            ok, problem, _ = ri.verify_manifest(tree, mp)
            self.assertFalse(ok)
            self.assertEqual(problem, "added c.txt")


class SbomShapeTests(unittest.TestCase):
    def _components(self):
        comps = {
            ("demo", "1.0.0", None): {
                "name": "demo", "version": "1.0.0", "source": None,
                "checksum": None, "scopes": [], "license": "MIT",
                "license_file": None, "license_origin": "tree-manifest"},
            ("serde", "1.0.0", "registry+https://github.com/rust-lang/"
                                "crates.io-index"): {
                "name": "serde", "version": "1.0.0",
                "source": "registry+https://github.com/rust-lang/"
                          "crates.io-index",
                "checksum": "a" * 64, "scopes": [],
                "license": "MIT OR Apache-2.0",
                "license_file": None, "license_origin": "registry-cache"},
            ("silent", "0.1.0", None): {
                "name": "silent", "version": "0.1.0", "source": None,
                "checksum": None, "scopes": [], "license": None,
                "license_file": None, "license_origin": "none"},
        }
        edges = {(("demo", "1.0.0", None),
                  ("serde", "1.0.0", "registry+https://github.com/rust-lang/"
                                     "crates.io-index"))}
        return comps, edges

    def test_spdx_shape_and_noassertion(self):
        comps, edges = self._components()
        doc = ri.build_spdx("tree", comps, edges)
        self.assertEqual(doc["spdxVersion"], "SPDX-2.3")
        self.assertEqual(doc["dataLicense"], "CC0-1.0")
        self.assertEqual(len(doc["packages"]), 3)
        silent = [p for p in doc["packages"] if p["name"] == "silent"][0]
        self.assertEqual(silent["licenseConcluded"], "NOASSERTION")
        rels = {(r["spdxElementId"], r["relationshipType"])
                for r in doc["relationships"]}
        self.assertIn(("SPDXRef-Package-demo-1.0.0-path", "DEPENDS_ON"), rels)

    def test_cyclonedx_shape(self):
        comps, edges = self._components()
        doc = ri.build_cyclonedx("tree", comps, edges)
        self.assertEqual(doc["bomFormat"], "CycloneDX")
        self.assertEqual(doc["specVersion"], "1.6")
        self.assertEqual(len(doc["components"]), 3)
        serde = [c for c in doc["components"] if c["name"] == "serde"][0]
        self.assertEqual(serde["licenses"],
                         [{"expression": "MIT OR Apache-2.0"}])
        self.assertEqual(serde["hashes"],
                         [{"alg": "SHA-256", "content": "a" * 64}])

    def test_deterministic_bytes(self):
        comps, edges = self._components()
        a = ri.canonical_bytes(ri.build_spdx("tree", comps, edges))
        b = ri.canonical_bytes(ri.build_spdx("tree", comps, edges))
        self.assertEqual(a, b)


if __name__ == "__main__":
    unittest.main()
