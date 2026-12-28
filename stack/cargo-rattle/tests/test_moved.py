# Copyright 2026 Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests for the `moved` record of rfcs/0000-package-index.md: a package file that
says `to` continues `from`, the versions before the record staying as they are, and
`add` and `update` working across such a move. No test opens a connection.

Run: python3 -B -m unittest discover -s tests -p 'test_*.py'
"""

import json
import tempfile
import unittest
from pathlib import Path

from test_cargo_rattle import _cwd, cargo_rattle, run_cargo_rattle
from test_update import FakeIndex, entry, sha_of, url_of

OLD = "github.com/someone/http"
NEW = "github.com/neworg/http"


def version_line(name, vers, from_addr=None, requires=None, sha=None):
    """One `version` record as the index writes it, with `from` only when asked for."""
    record = {
        "t": "version", "vers": vers, "url": url_of(name, vers),
        "sha256": sha if sha is not None else sha_of(name, vers),
        "size": 100, "crates": [name], "requires": requires or {}, "license": "Apache-2.0",
    }
    if from_addr is not None:
        record["from"] = from_addr
    return json.dumps(record, separators=(",", ":"))


def moved_line(from_addr, to_addr):
    return json.dumps({"t": "moved", "from": from_addr, "to": to_addr}, separators=(",", ":"))


def owners_line():
    return '{"t":"owners","github":[{"id":1000001,"login":"someone"}]}'


def write_file(index, name, lines):
    """A package file of the index at `index`, from raw JSON lines."""
    path = index.folder / "packages" / name[:2] / (name + ".json")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="")
    return path


class MovedRecordTests(unittest.TestCase):
    """`PackageFile` reads a `moved` record: the versions before it stay as they
    are, later versions carry `to`, and a malformed record is refused cleanly."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name)
        self.index = FakeIndex(self.dir / "index")

    def parse(self, *lines):
        data = ("\n".join(lines) + "\n").encode("utf-8")
        return cargo_rattle.PackageFile(data, "http")

    def test_a_move_between_versions_moves_the_current_address(self):
        file = self.parse(
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
        )
        self.assertEqual(file.address, NEW)
        self.assertIn(OLD, file.moved_from)
        self.assertIn("0.1.0", file.versions)
        self.assertIn("0.2.0", file.versions)

    def test_the_version_before_a_move_keeps_its_old_from(self):
        file = self.parse(
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
        )
        self.assertEqual(file.versions["0.1.0"]["from"], OLD)

    def test_a_move_before_any_version_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                moved_line(OLD, NEW),
                version_line("http", "0.1.0", NEW),
            )
        self.assertIn("before any version set `from`", ctx.exception.detail)

    def test_a_move_after_legacy_version_without_from_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0"),
                moved_line(OLD, NEW),
            )
        self.assertIn("before any version set `from`", ctx.exception.detail)

    def test_two_moves_in_order_are_tracked(self):
        third = "github.com/thirdorg/http"
        file = self.parse(
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.1.1", NEW),
            moved_line(NEW, third),
            version_line("http", "0.2.0", third),
        )
        self.assertEqual(file.address, third)
        self.assertEqual(file.moved_from, {OLD, NEW})

    def test_a_version_after_a_move_with_the_old_address_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0", OLD),
                moved_line(OLD, NEW),
                version_line("http", "0.2.0", OLD),  # wrong: should be NEW now
            )
        self.assertIn("one name in an index belongs to one address", ctx.exception.detail)

    def test_a_move_whose_from_is_not_the_current_address_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0", OLD),
                moved_line("github.com/other/http", NEW),  # OLD is current, not this
            )
        self.assertIn("moved", ctx.exception.detail)

    def test_an_address_change_without_a_moved_record_is_still_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0", OLD),
                version_line("http", "0.2.0", NEW),
            )
        self.assertIn("one name in an index belongs to one address", ctx.exception.detail)

    def test_a_move_that_moves_to_its_own_address_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0", OLD),
                moved_line(OLD, OLD),
            )
        self.assertIn("does not move to its own address", ctx.exception.detail)

    def test_a_move_with_a_bad_from_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(owners_line(), version_line("http", "0.1.0", OLD), moved_line("not an address", NEW))
        self.assertIn("`from`", ctx.exception.detail)

    def test_a_move_with_a_bad_to_is_refused(self):
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(owners_line(), version_line("http", "0.1.0", OLD), moved_line(OLD, "https://github.com/neworg/http"))
        self.assertIn("`to`", ctx.exception.detail)

    def test_moving_away_from_an_address_twice_is_refused(self):
        third = "github.com/thirdorg/http"
        with self.assertRaises(cargo_rattle.Refusal) as ctx:
            self.parse(
                owners_line(),
                version_line("http", "0.1.0", OLD),
                moved_line(OLD, NEW),
                moved_line(OLD, third),  # OLD already left
            )
        self.assertIn("is the address of http until then", ctx.exception.detail)

    def test_a_package_may_move_back_to_an_earlier_address(self):
        file = self.parse(
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
            moved_line(NEW, OLD),
            version_line("http", "0.3.0", OLD),
        )
        self.assertEqual(file.address, OLD)
        self.assertEqual(file.moved_from, {OLD, NEW})
        self.assertIn("0.3.0", file.versions)

    def test_a_moved_record_with_an_unknown_key_still_moves(self):
        """Readers ignore unknown keys, so a `moved` with an extra key is read."""
        line = json.dumps({"t": "moved", "from": OLD, "to": NEW, "extra": "ignored"})
        file = self.parse(
            owners_line(),
            version_line("http", "0.1.0", OLD),
            line,
            version_line("http", "0.2.0", NEW),
        )
        self.assertEqual(file.address, NEW)


class MovedCommandTests(unittest.TestCase):
    """`add`, `update` and the lock work across a `moved` record."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name)
        self.index = FakeIndex(self.dir / "index")
        self.prog = self.dir / "prog"
        self.prog.mkdir()
        self.manifest = self.prog / "Rattle.json"
        self.lock_path = self.prog / "Rattle.lock.json"

    def write_index_file(self, name, lines):
        return write_file(self.index, name, lines)

    def program(self, packages, **extra):
        self.manifest.write_text(json.dumps(dict(extra, packages=packages), indent=2) + "\n",
                                 encoding="utf-8")

    def run_command(self, *argv, code=0):
        with _cwd(self.prog):
            got, out, err = run_cargo_rattle(*argv)
        self.assertEqual(got, code, out + err)
        return out, err

    def packages(self):
        return json.loads(self.manifest.read_text())["packages"]

    def lock(self):
        return json.loads(self.lock_path.read_text())

    # --- add across a move

    def test_add_takes_the_newest_version_after_a_move(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
        ])
        out, _ = self.run_command("add", "http", "--index", str(self.index.folder))
        self.assertIn("added http 0.2.0", out)
        self.assertEqual(self.packages()["http"]["version"], "0.2.0")
        self.assertEqual(self.packages()["http"]["sha256"], sha_of("http", "0.2.0"))

    def test_add_by_version_before_a_move_still_works(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
        ])
        out, _ = self.run_command("add", "http@0.1.0", "--index", str(self.index.folder))
        self.assertIn("added http 0.1.0", out)
        self.assertEqual(self.packages()["http"]["version"], "0.1.0")
        self.assertEqual(self.packages()["http"]["url"], url_of("http", "0.1.0"))

    def test_add_after_moving_back_to_earlier_address_works(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", NEW),
            moved_line(NEW, OLD),
            version_line("http", "0.3.0", OLD),
        ])
        out, _ = self.run_command("add", "http", "--index", str(self.index.folder))
        self.assertIn("added http 0.3.0", out)
        self.assertEqual(self.packages()["http"]["version"], "0.3.0")

    def test_add_refuses_an_address_change_without_a_moved_record(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            version_line("http", "0.2.0", NEW),
        ])
        _, err = self.run_command("add", "http", "--index", str(self.index.folder), code=1)
        self.assertIn("index-invalid", err)
        self.assertIn("one name in an index belongs to one address", err)

    # --- update across a move

    def test_update_moves_a_package_across_a_moved_record(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.1.1", NEW),
        ])
        self.program({"http": entry("http", "0.1.0")})
        out, _ = self.run_command("update", "--index", str(self.index.folder))
        self.assertIn("updating http 0.1.0 -> 0.1.1", out)
        self.assertEqual(self.packages()["http"]["version"], "0.1.1")
        self.assertEqual(self.packages()["http"]["url"], url_of("http", "0.1.1"))
        self.assertEqual(self.packages()["http"]["sha256"], sha_of("http", "0.1.1"))

    def test_the_lock_after_a_move_holds_the_new_url_and_sha(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.1.1", NEW),
        ])
        self.program({"http": entry("http", "0.1.0")})
        self.run_command("update", "--index", str(self.index.folder))
        lock = self.lock()
        http_pkg = next(p for p in lock["packages"] if p["name"] == "http")
        self.assertEqual(http_pkg["version"], "0.1.1")
        self.assertEqual(http_pkg["source"]["url"], url_of("http", "0.1.1"))
        self.assertEqual(http_pkg["source"]["sha256"], sha_of("http", "0.1.1"))

    def test_update_with_no_newer_version_after_a_move_says_nothing_to_update(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
        ])
        self.program({"http": entry("http", "0.1.0")})
        out, _ = self.run_command("update", "--index", str(self.index.folder))
        self.assertIn("nothing to update", out)
        self.assertEqual(self.packages()["http"]["version"], "0.1.0")

    def test_a_bad_move_in_the_index_is_refused_by_update_and_nothing_is_written(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, OLD),  # moves to itself: invalid
            version_line("http", "0.2.0", NEW),
        ])
        self.program({"http": entry("http", "0.1.0")})
        before = self.manifest.read_text()
        _, err = self.run_command("update", "--index", str(self.index.folder), code=1)
        self.assertIn("index-invalid", err)
        self.assertIn("moved", err)
        self.assertEqual(self.manifest.read_text(), before)

    def test_a_version_after_a_move_with_the_wrong_from_is_refused_by_update(self):
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.2.0", OLD),  # wrong: should be NEW after the move
        ])
        self.program({"http": entry("http", "0.1.0")})
        _, err = self.run_command("update", "--index", str(self.index.folder), code=1)
        self.assertIn("index-invalid", err)

    # --- requires across a move

    def test_a_dependency_moves_across_and_its_from_is_honoured(self):
        """`update` follows a package whose dependency itself moved: the
        addressed `requires` names the post-move address and resolves to it."""
        ascii_old = "github.com/someone/ascii"
        ascii_new = "github.com/neworg/ascii"
        self.write_index_file("ascii", [
            owners_line(),
            version_line("ascii", "0.1.0", ascii_old),
            moved_line(ascii_old, ascii_new),
            version_line("ascii", "0.2.0", ascii_new),
        ])
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD),
            moved_line(OLD, NEW),
            version_line("http", "0.1.1", NEW, requires={
                "ascii": {"version": "0.2.0", "from": ascii_new}}),
        ])
        self.program({"http": entry("http", "0.1.0")})
        out, _ = self.run_command("update", "--index", str(self.index.folder))
        self.assertIn("updating http 0.1.0 -> 0.1.1", out)
        self.assertIn("ascii", self.packages())
        self.assertEqual(self.packages()["ascii"]["version"], "0.2.0")

    def test_an_addressed_requires_naming_the_old_address_is_refused_after_a_move(self):
        """Open question 10 of the RFC: a `requires` that names the address a
        package had before its `moved` record is refused with both addresses
        named (an older release would have skipped the record)."""
        ascii_old = "github.com/someone/ascii"
        ascii_new = "github.com/neworg/ascii"
        self.write_index_file("ascii", [
            owners_line(),
            version_line("ascii", "0.1.0", ascii_old),
            moved_line(ascii_old, ascii_new),
            version_line("ascii", "0.2.0", ascii_new),
        ])
        self.write_index_file("http", [
            owners_line(),
            version_line("http", "0.1.0", OLD, requires={
                "ascii": {"version": "0.2.0", "from": ascii_old}}),
        ])
        self.program({"http": entry("http", "0.1.0")})
        _, err = self.run_command("update", "--index", str(self.index.folder), code=1)
        self.assertIn(ascii_old, err)
        self.assertIn(ascii_new, err)


if __name__ == "__main__":
    unittest.main()
