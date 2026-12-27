# Copyright 2026 Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests for RFC #723: `from` in `requires` and package addresses in records."""

import importlib.machinery
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TESTS_DIR = Path(__file__).resolve().parent
CARGO_RATTLE = TESTS_DIR.parent / "cargo-rattle"


def load_module():
    spec = importlib.util.spec_from_loader(
        "cargo_rattle_rfc723",
        importlib.machinery.SourceFileLoader("cargo_rattle_rfc723", str(CARGO_RATTLE)),
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def run_cli(*args, cwd):
    env = os.environ.copy()
    env.pop("RATTLE_COMPILER", None)
    r = subprocess.run(
        [sys.executable, str(CARGO_RATTLE), *args],
        cwd=str(cwd), capture_output=True, text=True, env=env,
    )
    return r.returncode, r.stdout, r.stderr


def make_version_record(name, vers, *, from_addr=None, requires=None, sha="a" * 64):
    rec = {
        "t": "version",
        "vers": vers,
        "url": f"https://github.com/someone/{name}/releases/download/v{vers}/{name}-{vers}.zip",
        "sha256": sha,
        "size": 1024,
        "crates": [name.replace("-", "_")],
        "requires": requires if requires is not None else {},
        "license": "Apache-2.0",
    }
    if from_addr is not None:
        rec["from"] = from_addr
    return rec


def write_index_pkg(index: Path, name: str, records: list):
    folder = index / "packages" / name[:2]
    folder.mkdir(parents=True, exist_ok=True)
    lines = [json.dumps({"t": "owners", "github": [{"id": 1, "login": "someone"}]})]
    lines += [json.dumps(r) for r in records]
    (folder / f"{name}.json").write_text("\n".join(lines) + "\n", encoding="utf-8")


class AddressValidationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = load_module()

    def test_valid_addresses(self):
        valid = [
            "github.com/someone/http",
            "github.com/someone/ascii",
            "example.org/sse_events",
            "gitlab.com/owner/repo/subfolder",
            "codeberg.org/user/project-v2",
            "a.io/x",
            "maraca.dev/seeds/hex_codec~1.0",
        ]
        for addr in valid:
            with self.subTest(addr=addr):
                self.assertIsNone(self.mod.address_problem(addr))

    def test_invalid_addresses(self):
        invalid = [
            "",
            "my.domain.io",  # missing path
            "https://github.com/someone/http",
            "HTTPS://github.com/someone/http",
            "github.com:443/someone/http",
            "127.0.0.1/someone/http",
            "github.com/someone/HTTP",
            "github.com/someone/http/",
            "github.com//double",
            "github.com/./dot",
            "github.com/../parent",
            "github.com/someone/http.git",
            "github.com/someone/foo bar",
            "github.com/someone/foo+bar",
            "github.com/someone/foo%20bar",
            "github.com/" + "a" * 200,
        ]
        for addr in invalid:
            with self.subTest(addr=addr):
                self.assertIsNotNone(self.mod.address_problem(addr), addr)


class RecordAndPackageFileTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = load_module()

    def test_check_version_record_accepts_legacy_and_new_requires(self):
        legacy = make_version_record("http", "0.1.0", requires={"ascii": "0.2.0"})
        self.mod.check_version_record(legacy, "http")

        new_form = make_version_record(
            "http",
            "0.1.1",
            from_addr="github.com/someone/http",
            requires={"ascii": {"version": "0.2.0", "from": "github.com/someone/ascii"}},
        )
        self.mod.check_version_record(new_form, "http")

    def test_check_version_record_rejects_bad_requires_objects(self):
        bad_cases = [
            {"ascii": {"version": "0.2.0"}},  # missing `from`
            {"ascii": {"from": "github.com/someone/ascii", "version": "0.2.0"}},  # wrong key order
            {"ascii": {"version": "0.2.0", "from": "github.com/someone/ascii", "extra": 1}},
            {"ascii": {"version": "0.2.0", "from": "https://github.com/someone/ascii"}},
        ]
        for reqs in bad_cases:
            with self.subTest(reqs=reqs):
                rec = make_version_record("http", "0.1.0", requires=reqs)
                with self.assertRaises(self.mod.Refusal):
                    self.mod.check_version_record(rec, "http")

    def test_package_file_enforces_single_address_per_name(self):
        rec1 = make_version_record("http", "0.1.0", from_addr="github.com/alice/http")
        rec2_same = make_version_record("http", "0.1.1", from_addr="github.com/alice/http", sha="b" * 64)
        rec2_diff = make_version_record("http", "0.1.1", from_addr="github.com/bob/http", sha="b" * 64)

        good_data = (json.dumps(rec1) + "\n" + json.dumps(rec2_same) + "\n").encode("utf-8")
        pf = self.mod.PackageFile(good_data, "http")
        self.assertEqual(pf.address, "github.com/alice/http")

        bad_data = (json.dumps(rec1) + "\n" + json.dumps(rec2_diff) + "\n").encode("utf-8")
        with self.assertRaises(self.mod.Refusal) as ctx:
            self.mod.PackageFile(bad_data, "http")
        self.assertIn("one name in an index belongs to one address", ctx.exception.detail)


class AddAndUpdateResolverTests(unittest.TestCase):
    def test_add_and_update_resolve_matching_from(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            index = root / "index"
            write_index_pkg(index, "ascii", [
                make_version_record("ascii", "0.2.0", from_addr="github.com/someone/ascii", sha="1" * 64),
            ])
            write_index_pkg(index, "http", [
                make_version_record(
                    "http",
                    "0.1.0",
                    from_addr="github.com/someone/http",
                    requires={"ascii": {"version": "0.2.0", "from": "github.com/someone/ascii"}},
                    sha="2" * 64,
                ),
            ])
            prog = root / "app"
            prog.mkdir()
            (prog / "Rattle.json").write_text(json.dumps({"packages": {}}) + "\n", encoding="utf-8")

            code, out, err = run_cli("add", "http", "--index", str(index), cwd=prog)
            self.assertEqual(code, 0, out + err)
            self.assertIn("note: it requires ascii 0.2.0", out)
            manifest = json.loads((prog / "Rattle.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["packages"]["http"]["version"], "0.1.0")
            # `from` stays out of Rattle.json `packages` until crates.bzl takes it.
            self.assertNotIn("from", manifest["packages"]["http"])

            code, out, err = run_cli("update", "--index", str(index), cwd=prog)
            self.assertEqual(code, 0, out + err)
            manifest = json.loads((prog / "Rattle.json").read_text(encoding="utf-8"))
            self.assertIn("ascii", manifest["packages"])
            self.assertEqual(manifest["packages"]["ascii"]["version"], "0.2.0")

    def test_update_refuses_mismatched_from_in_index(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            index = root / "index"
            write_index_pkg(index, "ascii", [
                make_version_record("ascii", "0.2.0", from_addr="github.com/other/ascii", sha="1" * 64),
            ])
            write_index_pkg(index, "http", [
                make_version_record(
                    "http",
                    "0.1.0",
                    from_addr="github.com/someone/http",
                    requires={"ascii": {"version": "0.2.0", "from": "github.com/someone/ascii"}},
                    sha="2" * 64,
                ),
            ])
            prog = root / "app"
            prog.mkdir()
            (prog / "Rattle.json").write_text(json.dumps({"packages": {}}) + "\n", encoding="utf-8")

            code, out, err = run_cli("add", "http", "--index", str(index), cwd=prog)
            self.assertEqual(code, 0, out + err)
            code, out, err = run_cli("update", "--index", str(index), cwd=prog)
            self.assertNotEqual(code, 0)
            self.assertIn("github.com/someone/ascii", out + err)
            self.assertIn("github.com/other/ascii", out + err)

    def test_update_refuses_two_packages_requiring_different_from(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            index = root / "index"
            write_index_pkg(index, "hex", [
                make_version_record("hex", "0.1.0", from_addr="github.com/alice/hex", sha="1" * 64),
            ])
            write_index_pkg(index, "alpha", [
                make_version_record(
                    "alpha",
                    "0.1.0",
                    from_addr="github.com/a/alpha",
                    requires={"hex": {"version": "0.1.0", "from": "github.com/alice/hex"}},
                    sha="2" * 64,
                ),
            ])
            write_index_pkg(index, "beta", [
                make_version_record(
                    "beta",
                    "0.1.0",
                    from_addr="github.com/b/beta",
                    requires={"hex": {"version": "0.1.0", "from": "github.com/bob/hex"}},
                    sha="3" * 64,
                ),
            ])
            prog = root / "app"
            prog.mkdir()
            (prog / "Rattle.json").write_text(json.dumps({"packages": {}}) + "\n", encoding="utf-8")

            for pkg in ("alpha", "beta"):
                code, out, err = run_cli("add", pkg, "--index", str(index), cwd=prog)
                self.assertEqual(code, 0, out + err)

            code, out, err = run_cli("update", "--index", str(index), cwd=prog)
            self.assertNotEqual(code, 0)
            msg = out + err
            self.assertIn("alpha 0.1.0", msg)
            self.assertIn("beta 0.1.0", msg)
            self.assertIn("github.com/alice/hex", msg)
            self.assertIn("github.com/bob/hex", msg)


if __name__ == "__main__":
    unittest.main()
