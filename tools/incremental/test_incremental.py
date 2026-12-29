# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Unit tests of tools/incremental that need no compiler: the store, the reading of sources, the keys of a step, what
compare.py accepts as the same, and a live session against a stand-in compiler. They run on Windows too, except the
session and the ones that run a program: the build itself needs x86-64 Linux."""
import contextlib
import hashlib
import io
import os
import platform
import stat
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402
import compare  # noqa: E402
import crates  # noqa: E402
import given  # noqa: E402
from sources import Changed, Reader, Sources  # noqa: E402
from store import File, Store, key_of, sha256_of  # noqa: E402


def write(path, text):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


class StoreTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="store-"))
        self.addCleanup(self.clean)
        self.store = Store(self.folder)
        self.addCleanup(self.store.close)

    def clean(self):
        for base, _, names in os.walk(self.folder):
            for name in names:
                try:
                    os.chmod(os.path.join(base, name), stat.S_IWRITE | stat.S_IREAD)
                except OSError:
                    pass

    def test_a_kept_result_is_found_again_under_its_key(self):
        made = write(self.folder / "out.rto", "the object")
        expected = sha256_of(made)
        found = self.store.put("key1", {"object": made}, 1.5)
        self.assertEqual(found["object"].sha, expected)
        again = self.store.find("key1")
        self.assertIsNotNone(again)
        self.assertEqual(again["object"].sha, found["object"].sha)
        self.assertEqual(again["object"].path, found["object"].path)

    def test_a_result_that_was_changed_is_not_used(self):
        made = write(self.folder / "out.rto", "the object")
        self.store.put("key1", {"object": made})
        place = Path(self.store.find("key1")["object"].path)
        place.chmod(stat.S_IWRITE | stat.S_IREAD)
        place.write_text("changed", encoding="utf-8")
        self.assertIsNone(self.store.find("key1"))

    def test_a_kept_file_changed_with_its_size_and_time_restored_is_not_used(self):
        made = write(self.folder / "out.rto", "the object")
        self.store.put("key1", {"object": made})
        place = Path(self.store.find("key1")["object"].path)
        state = place.stat()
        place.chmod(stat.S_IWRITE | stat.S_IREAD)
        place.write_text("THE OBJECT", encoding="utf-8")  # the same length, so only the content says it changed
        os.utime(place, ns=(state.st_atime_ns, state.st_mtime_ns))
        self.assertIsNone(self.store.find("key1"))

    def test_a_broken_record_is_not_used(self):
        (self.store.results / "key1.json").write_text("{not json", encoding="utf-8")
        self.assertIsNone(self.store.find("key1"))

    def test_the_same_content_kept_twice_leaves_one_file_and_both_records(self):
        first = write(self.folder / "a.rto", "same")
        second = write(self.folder / "b.rto", "same")
        one = self.store.put("key1", {"object": first})
        two = self.store.put("key2", {"object": second})
        self.assertEqual(one["object"].path, two["object"].path)
        self.store.shrink(1 << 40)  # far under the limit, so nothing goes
        self.assertIsNotNone(self.store.find("key1"))
        self.assertIsNotNone(self.store.find("key2"))

    def test_shrink_removes_what_no_record_names_and_what_was_cut_off(self):
        made = write(self.folder / "out.rto", "kept")
        self.store.put("key1", {"object": made})
        orphan = self.store.files / ("0" * 64 + ".rto")
        orphan.write_bytes(b"nobody names me")
        left = self.store.scratch()
        (left / "half").write_text("cut off", encoding="utf-8")
        self.store.shrink(1 << 40)
        self.assertFalse(orphan.exists())
        self.assertEqual(list(self.store.tmp.iterdir()), [])
        self.assertIsNotNone(self.store.find("key1"))

    def test_shrink_removes_the_least_used_cheap_result_first(self):
        cheap = write(self.folder / "cheap.rto", "cheap")
        costly = write(self.folder / "costly.rto", "costly" * 20_000)
        self.store.put("cheap", {"object": cheap}, 1.0)
        self.store.put("costly", {"object": costly}, 120.0)
        # A limit between what is left after the cheap one and what is there now: the cheap one goes, the costly stays.
        before = self.store.size()
        room = os.path.getsize(self.store.results / "cheap.json") + os.path.getsize(Path(self.store.find("cheap")["object"].path))
        self.store.shrink(before - room + 1)
        self.assertIsNone(self.store.find("cheap"))
        self.assertIsNotNone(self.store.find("costly"))

    def test_a_key_sees_the_order_of_its_parts(self):
        self.assertNotEqual(key_of(["a", ["b"]]), key_of([["a"], "b"]))
        self.assertEqual(key_of(["a", 1]), key_of(["a", 1]))


class SourcesTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="sources-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))
        self.reader = Reader()

    def test_a_file_is_read_once_however_often(self):
        path = write(self.folder / "a.rt", "pub fn f() {}")
        first = self.reader.read(path)
        self.reader.read(path)
        self.assertEqual(len(self.reader.known), 1)
        self.assertEqual(first[0], hashlib.sha256(b"pub fn f() {}").hexdigest())

    def test_a_file_that_is_not_there_has_no_hash(self):
        hash_, state, included = self.reader.read(self.folder / "missing.rt")
        self.assertIsNone(hash_)
        self.assertIsNone(state)
        self.assertEqual(included, ())

    def test_included_files_are_named(self):
        path = write(self.folder / "a.rt", 'const X: &str = include_str!("data.txt");\nconst Y: &[u8] = include_bytes!("b.bin");')
        _, _, included = self.reader.read(path)
        self.assertEqual(included, ("data.txt", "b.bin"))

    def test_a_folder_gives_every_file_under_its_name(self):
        write(self.folder / "crate/src/a.rt", "a")
        write(self.folder / "crate/src/sub/b.rt", "b")
        sources = Sources(self.reader).add_folder(self.folder / "crate", "crate")
        self.assertEqual(sorted(sources.hashes), ["crate/src/a.rt", "crate/src/sub/b.rt"])
        sources.check()

    def test_a_file_written_while_the_step_ran_is_a_change(self):
        path = write(self.folder / "crate/src/a.rt", "a")
        sources = Sources(self.reader).add_folder(self.folder / "crate", "crate")
        path.write_text("changed", encoding="utf-8")
        os.utime(path, ns=(path.stat().st_atime_ns + 10**9, path.stat().st_mtime_ns + 10**9))
        with self.assertRaises(Changed):
            sources.check()

    def test_a_file_added_or_removed_while_the_step_ran_is_a_change(self):
        write(self.folder / "crate/src/a.rt", "a")
        sources = Sources(self.reader).add_folder(self.folder / "crate", "crate")
        write(self.folder / "crate/src/b.rt", "b")
        with self.assertRaises(Changed):
            sources.check()
        sources2 = Sources(self.reader).add_folder(self.folder / "crate", "crate")
        (self.folder / "crate/src/b.rt").unlink()
        with self.assertRaises(Changed):
            sources2.check()

    def test_an_included_file_outside_the_folder_is_read_too(self):
        write(self.folder / "crate/src/a.rt", 'const X: &str = include_str!("../../data.txt");')
        write(self.folder / "data.txt", "data")
        sources = Sources(self.reader).add_folder(self.folder / "crate", "crate")
        self.assertIn("crate/../data.txt", sources.hashes)

    def test_a_link_to_a_folder_is_followed_but_not_in_circles(self):
        try:
            (self.folder / "real").mkdir()
            write(self.folder / "real/a.rt", "a")
            os.symlink(self.folder / "real", self.folder / "link")
        except (OSError, NotImplementedError):
            self.skipTest("symlinks need rights on this machine")
        names = [name for name, _ in __import__("sources").files_below(self.folder)]
        self.assertIn("link/a.rt", names)
        self.assertIn("real/a.rt", names)


class CratesTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="crates-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))
        self.rattle = self.folder / "rattle"
        for crate, deps in (("library/core", ""), ("library/os", '\nrattle_library(name = "os", deps = [\n    "//library/core",\n])'),
                            ("library/std", '\nrattle_library(name = "std", deps = [\n    "//library/os",\n    "//library/core",\n])')):
            write(self.rattle / crate / "BUILD.bazel", f'rattle_library(name = "{crate.split("/")[-1]}"{deps}')
            write(self.rattle / crate / "src/lib.rt", f"// {crate}\n")

    def test_names_and_folders(self):
        self.assertEqual(crates.name_of("library/core"), "core")
        self.assertEqual(crates.name_of("compiler/cli/rattle:rattle"), "rattle")
        self.assertEqual(crates.folder_of("compiler/cli/rattle:rattle"), "compiler/cli/rattle")

    def test_a_crate_comes_after_what_it_needs(self):
        order = crates.Crates(self.rattle, "library/std").order
        self.assertEqual(order.index("library/core") < order.index("library/os") < order.index("library/std"), True)

    def test_every_crate_needs_core(self):
        self.assertEqual(crates.Crates(self.rattle, "library/os").dependencies["library/os"], ["library/core"])
        self.assertEqual(crates.Crates(self.rattle, "library/core").dependencies["library/core"], [])

    def test_a_step_key_follows_what_it_reads(self):
        reader = Reader()
        first = write(self.folder / "a.rt", "a")
        sources = Sources(reader).add_file(first, "a.rt")
        compiler = File(self.folder / "rattle", "0" * 64)
        one = crates.Step("interface", "library/core", compiler, [crates.Out("interface")], ["interface"], sources)
        two = crates.Step("interface", "library/core", compiler, [crates.Out("interface")], ["interface"], sources)
        self.assertEqual(one.key(), two.key())
        first.write_text("changed", encoding="utf-8")
        changed = Sources(Reader()).add_file(first, "a.rt")
        three = crates.Step("interface", "library/core", compiler, [crates.Out("interface")], ["interface"], changed)
        self.assertNotEqual(one.key(), three.key())

    def test_a_step_key_follows_the_compiler_and_its_words(self):
        compiler = File(self.folder / "rattle", "0" * 64)
        other = File(self.folder / "rattle", "1" * 64)
        words = [crates.Out("interface")]
        base = crates.Step("interface", "library/core", compiler, words, ["interface"])
        self.assertNotEqual(base.key(), crates.Step("interface", "library/core", other, words, ["interface"]).key())
        self.assertNotEqual(base.key(), crates.Step("bodies", "library/core", compiler, words, ["interface"]).key())
        self.assertNotEqual(base.key(), crates.Step("interface", "library/core", compiler, [crates.Out("bodies")], ["interface"]).key())

    def test_an_own_std_object_takes_every_earlier_crate_as_make_std_sh_does(self):
        # A graph where a crate in the middle has fewer dependencies than the crates before it: `global` needs only
        # `core`, but `os` and `access` come before it, as in the library of the checkout.
        for crate, deps in (("library/access", ["//library/os"]), ("library/global", []),
                            ("library/std", ["//library/access", "//library/global"])):
            listed = "".join(f'        "{dep}",\n' for dep in deps)
            write(self.rattle / crate / "BUILD.bazel", f'rattle_library(\n    name = "{crate.split("/")[-1]}",\n    deps = [\n{listed}    ],\n)\n')
            write(self.rattle / crate / "src/lib.rt", f"// {crate}\n")
        graph = crates.Crates(self.rattle, "library/std")
        self.assertEqual(graph.order, ["library/core", "library/os", "library/access", "library/global", "library/std"])
        reader = Reader()
        sources = {crate: Sources(reader).add_file(self.rattle / crate / "src/lib.rt", crate) for crate in graph.order}
        sources[crates.PROFILE] = Sources(reader).add_file(write(self.folder / "profile.txt", "profile"), crates.PROFILE)
        compiler = File(self.rattle / "rattle", "0" * 64)
        for own_std, expected in ((True, ["library/core", "library/os", "library/access"]), (False, ["library/core"])):
            plan = crates.Plan(graph, sources, compiler, "O3", {}, (), own_std=own_std, contracts=True)
            step = plan.objects["library/global"]
            took = [word.step.crate for word in step.words if isinstance(word, crates.Of) and word.step.crate != "library/global"]
            self.assertEqual(took, expected)
            self.assertEqual(sorted(plan.contract_lists), sorted(graph.order))  # the contract-list step of every crate, as make-std.sh runs it


class CompareTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="compare-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))

    def object(self, name, files, code=b"the code"):
        listed = b"\n".join(files)
        path = self.folder / name
        path.write_bytes(b"rattle 0123456789abcdef object\n" + struct.pack("<Q", len(listed)) + listed + code)
        return path

    def test_code_of_ignores_the_list_of_files(self):
        one = self.object("one.rto", [b"a.rt", b"b.rt"])
        two = self.object("two.rto", [b"a.rt", b"c.rt", b"d.rt"])
        self.assertEqual(compare.code_of(one), compare.code_of(two))

    def test_code_of_refuses_what_is_no_object(self):
        bad = self.folder / "bad.rto"
        bad.write_bytes(b"not an object\n")
        with self.assertRaises(crates.Failed):
            compare.code_of(bad)

    def test_at_dev_an_object_with_another_list_but_the_same_code_is_the_same(self):
        one = self.object("one.rto", [b"a.rt"], b"same code")
        two = self.object("two.rto", [b"a.rt", b"b.rt"], b"same code")
        self.assertTrue(compare.is_same("object of core", one, two, "dev"))
        self.assertFalse(compare.is_same("object of core", one, two, "O3"))
        self.assertFalse(compare.is_same("interface of core", one, two, "dev"))


class GivenTest(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="given-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))

    def test_the_version_line_and_the_commit(self):
        found = given.VERSION.search("rattle 0.1.0-preview.4 (commit 9e57822798fe1ee3dd8db771fc9cd88ac631c053, target x86_64-unknown-linux-gnu)")
        self.assertEqual(found[2], "9e57822798fe1ee3dd8db771fc9cd88ac631c053")
        self.assertIsNone(given.VERSION.search("rattle: command not found"))
        self.assertTrue(given.COMMIT.match("9" * 40))
        self.assertFalse(given.COMMIT.match("main"))

    def test_a_compiler_from_below_is_measured_in_commits_of_its_sources(self):
        git = lambda *words: subprocess.run(["git", "-c", "user.name=x", "-c", "user.email=x@x", *words],  # noqa: E731
                                            cwd=self.folder, check=True, capture_output=True, text=True).stdout.strip()
        git("init", "-q")
        write(self.folder / "rattle/compiler/base/src/a.rt", "a")
        git("add", ".")
        git("commit", "-qm", "first")
        old = git("rev-parse", "HEAD")
        write(self.folder / "rattle/library/core/src/b.rt", "b")
        git("add", ".")
        git("commit", "-qm", "second")
        judge = given.judge(self.folder, self.folder / "rattle", "test", old)
        self.assertTrue(judge.is_ancestor)
        self.assertEqual(judge.distance, 1)  # the second commit touched the library
        unknown = given.judge(self.folder, self.folder / "rattle", "test", "f" * 40)
        self.assertIsNone(unknown.distance)
        self.assertFalse(unknown.is_ancestor)

    def test_a_compiler_built_from_changed_sources_says_which_files_those_are(self):
        git = lambda *words: subprocess.run(["git", "-c", "user.name=x", "-c", "user.email=x@x", *words],  # noqa: E731
                                            cwd=self.folder, check=True, capture_output=True, text=True).stdout.strip()
        git("init", "-q")
        write(self.folder / "rattle/compiler/base/src/a.rt", "a")
        git("add", ".")
        git("commit", "-qm", "first")
        old = git("rev-parse", "HEAD")
        write(self.folder / "rattle/compiler/base/src/a.rt", "changed")
        git("add", ".")
        git("commit", "-qm", "second")
        judge = given.judge(self.folder, self.folder / "rattle", "test", old)
        changes = given.compiler_changes(self.folder, judge)
        self.assertEqual(changes, ["rattle/compiler/base/src/a.rt"])

    def test_a_compiler_that_says_nothing_cannot_be_judged_and_says_so(self):
        # The seed that CI starts from is such a compiler: it has no `--version`, and the fit check cannot tell.
        silent = given.judge(self.folder, self.folder / "rattle", "test", None)
        self.assertIsNone(silent.distance)
        self.assertFalse(silent.is_ancestor)
        self.assertIsNone(given.compiler_changes(self.folder, silent))
        self.assertIn("says nothing", silent.describe())

    def test_the_fit_check_reads_the_rule_of_tools_ci_compiler_py(self):
        # A module of a crate under `specs/`, and a file under `third_party`, are compiler sources: the old pathspecs
        # left both out, so a change in either went unseen and the tool said the sources matched.
        git = lambda *words: subprocess.run(["git", "-c", "user.name=x", "-c", "user.email=x@x", *words],  # noqa: E731
                                            cwd=self.folder, check=True, capture_output=True, text=True).stdout.strip()
        git("init", "-q")
        write(self.folder / "rattle/compiler/proving/statements/src/functions/specs/triples.rt", "a")
        write(self.folder / "rattle/third_party/closures/captures.rt", "a")
        write(self.folder / "antt/docs/guide.md", "a")  # no compiler input: left out
        git("add", ".")
        git("commit", "-qm", "first")
        old = git("rev-parse", "HEAD")
        write(self.folder / "rattle/compiler/proving/statements/src/functions/specs/triples.rt", "changed")
        write(self.folder / "rattle/third_party/closures/captures.rt", "changed")
        git("add", ".")
        git("commit", "-qm", "second")
        judge = given.judge(self.folder, self.folder / "rattle", "test", old)
        changes = given.compiler_changes(self.folder, judge)
        self.assertEqual(changes, ["rattle/compiler/proving/statements/src/functions/specs/triples.rt",
                                   "rattle/third_party/closures/captures.rt"])


def checkout(folder, graph, top):
    """A git repository with a rattle/ folder: each crate a BUILD.bazel that names its dependencies and a src/lib.rt."""
    root = Path(folder)
    for crate, deps in graph.items():
        listed = "".join(f'        "//{dep}",\n' for dep in deps)
        write(root / "rattle" / crate / "BUILD.bazel", f'rattle_library(\n    name = "{crates.name_of(crate)}",\n    deps = [\n{listed}    ],\n)\n')
        write(root / "rattle" / crate / "src/lib.rt", f"// {crate}\n")
    git = lambda *words: subprocess.run(["git", "-c", "user.name=x", "-c", "user.email=x@x", *words],  # noqa: E731
                                        cwd=root, check=True, capture_output=True, text=True).stdout.strip()
    git("init", "-q")
    git("add", ".")
    git("commit", "-qm", "first")
    return root, git("rev-parse", "HEAD")


class PrepareTest(unittest.TestCase):
    """prepare_live_sources, with the three prerequisite steps already kept: it must write the generated crates."""

    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="prepare-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))
        root, commit = checkout(self.folder / "checkout", {
            "library/core": [],
            "compiler/driver": ["library/core"],
            "compiler/cli/rattle": ["compiler/driver"],
            "compiler/cli/bootstrap": ["compiler/driver"],
        }, "compiler/cli/rattle")
        self.root, self.commit = root, commit
        self.store = Store(self.folder / "store")
        self.addCleanup(self.store.close)
        self.given = given.judge(self.root, self.folder / "rattle", "test", self.commit)
        self.given.file = File(str(self.folder / "rattle"), "0" * 64)

    def test_it_writes_the_three_generated_crates_from_what_is_kept(self):
        tool = build.Build(self.root, self.store, self.given, "dev", True, False)
        steps = {step.kind: step for step in tool.steps if step.kind in ("antt", "generate", "source-hash")}
        antt, generate, source_hash = steps["antt"], steps["generate"], steps["source-hash"]
        antt_file = write(self.folder / "antt", "fake antt\n")
        antt.results = {"antt": File(str(antt_file), sha256_of(antt_file))}
        self.store.put(antt.key(), {"antt": antt_file})
        listings, logic = write(self.folder / "listings.rt", "// listings\n"), write(self.folder / "logic.rt", "// logic\n")
        generate.results = {"listings": File(str(listings), sha256_of(listings)), "logic-hashes": File(str(logic), sha256_of(logic))}
        self.store.put(generate.key(), {"listings": listings, "logic-hashes": logic})
        source = write(self.folder / "source.rt", "// source\n")
        self.store.put(source_hash.key(), {"source": source})
        build.prepare_live_sources(self.root, self.store, self.given, 1)
        rattle = self.root / "rattle"
        self.assertEqual((rattle / "build/compiler/backend/abi/tables/listings/src/lib.rt").read_text(encoding="utf-8"), "// listings\n")
        self.assertEqual((rattle / "build/compiler/proving/logic-hashes/src/lib.rt").read_text(encoding="utf-8"), "// logic\n")
        self.assertEqual((rattle / "build/compiler/cli/source-hash/src/lib.rt").read_text(encoding="utf-8"), "// source\n")


NEEDS_LINUX = unittest.skipIf(platform.system() != "Linux" or platform.machine() != "x86_64",
                              "it runs a compiler, as the build itself does, and that is x86-64 Linux")


@NEEDS_LINUX
class NamedCompilerTest(unittest.TestCase):
    """--compiler accepts a compiler that says nothing, as the text at the top of given.py says, and refuses no file."""

    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="named-"))
        self.addCleanup(lambda: __import__("shutil").rmtree(self.folder, ignore_errors=True))
        self.store = Store(self.folder / "store")
        self.addCleanup(self.store.close)

    def stand_in(self, text):
        path = self.folder / "rattle"
        path.write_text(text, encoding="utf-8")
        path.chmod(0o755)
        return path

    def test_a_named_compiler_that_says_nothing_is_accepted(self):
        found = given.find(self.folder, self.store, build.say, str(self.stand_in("#!/bin/sh\nexit 0\n")))
        self.assertIsNone(found.commit)
        self.assertIsNone(found.distance)
        self.assertIsNotNone(found.file)
        self.assertTrue(Path(found.file.path).is_file())

    def test_a_named_file_that_is_no_compiler_is_refused(self):
        missing = self.folder / "no-such-file"
        with self.assertRaises(given.NoCompiler):
            given.find(self.folder, self.store, build.say, str(missing))
        not_a_compiler = self.folder / "notes.txt"
        not_a_compiler.write_text("no compiler here", encoding="utf-8")
        with self.assertRaises(given.NoCompiler):
            given.find(self.folder, self.store, build.say, str(not_a_compiler))

    def test_a_missing_compiler_ends_with_status_2(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = build.main(["--compiler", str(self.folder / "no-such-file"), "--offline",
                                 "--store", str(self.folder / "store2")])
        self.assertEqual(status, 2)
        self.assertIn("is no file", err.getvalue())


@NEEDS_LINUX
class SessionTest(unittest.TestCase):
    """A live session against a stand-in compiler: the answers of the builds, and going on after a failure.

    The stand-in plays the part of `build --incremental` as rattle/compiler/cli/rattle/src/build/incremental.rt
    writes it: it builds and answers by itself, and only then waits for a line. The session must read the first answer
    before it sends anything, and must go on when a build fails.
    """

    def setUp(self):
        self.folder = Path(tempfile.mkdtemp(prefix="session-"))
        self.addCleanup(self.clean)
        chain = ["core", "os", "access", "heap", "global", "alloc", "std"]
        crates = {"library/core": []}
        crates.update({f"library/{name}": [f"library/{chain[i - 1]}"] for i, name in enumerate(chain[1:], start=1)})
        self.root, self.commit = checkout(self.folder / "checkout", crates, "library/std")
        self.store = Store(self.folder / "store")
        self.addCleanup(self.store.close)
        self.log = self.folder / "builds.log"
        self.ran = self.folder / "ran.log"

    def clean(self):
        for base, _, names in os.walk(self.folder):
            for name in names:
                try:
                    os.chmod(os.path.join(base, name), stat.S_IWRITE | stat.S_IREAD)
                except OSError:
                    pass
        __import__("shutil").rmtree(self.folder, ignore_errors=True)

    def stand_in(self, fail_on):
        """The compiler stand-in: `--version` says the checkout's commit; `build` answers each build and waits for a line."""
        path = self.folder / "rattle-stand-in"
        path.write_text(f'''#!/usr/bin/env python3
import os
import sys

COMMIT = "{self.commit}"
LOG = r"{self.log}"
RUNS = r"{self.ran}"
FAIL_ON = {fail_on}


def wait_for_line():
    # As the real compiler does: it waits for a line, and ends when its input ends.
    while True:
        byte = sys.stdin.buffer.read(1)
        if not byte:
            sys.exit(0)
        if byte == b"\\n":
            return


args = sys.argv[1:]
if "--version" in args:
    print(f"rattle 0.0-test (commit {{COMMIT}}, target x86_64-unknown-linux-gnu)")
    sys.exit(0)
output = args[args.index("--output") + 1]
round_ = 0
while True:
    round_ += 1
    failed = round_ == FAIL_ON
    if not failed:
        with open(output, "w") as program:
            program.write(f"#!/bin/sh\\necho ran >> {{RUNS}}\\nexit 0\\n")
        os.chmod(output, 0o755)
    with open(LOG, "a") as log:
        log.write(f"build {{round_}}" + (" failed\\n" if failed else "\\n"))
    sys.stdout.write("failed\\n" if failed else "ok\\n")
    sys.stdout.flush()
    wait_for_line()
''', encoding="utf-8")
        path.chmod(0o755)
        return path

    def session(self, fails_on, keys):
        hello = write(self.root / "hello.rt", "// hello\n")
        options = build.arguments(["--session", "--compiler", str(self.stand_in(fails_on)), "--run", str(hello),
                                          "--store", str(self.folder / "store"), "--jobs", "1"])
        old_stdin, sys.stdin = sys.stdin, io.StringIO("".join(key + "\n" for key in keys))
        out, err = io.StringIO(), io.StringIO()
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                status = build.live_session(self.root, self.store, options)
        finally:
            sys.stdin = old_stdin
        return status, out.getvalue(), err.getvalue()

    def test_each_enter_builds_once_and_the_session_goes_on_after_a_failure(self):
        # The second build fails, as the compiler answers `failed` and waits for the next line: the session must go on.
        # Three Enters and a `q` are three builds after the first, which the compiler runs by itself.
        status, _, err = self.session(2, ["", "", "q"])
        self.assertEqual(status, 0)
        self.assertEqual(self.log.read_text(encoding="utf-8").splitlines(), ["build 1", "build 2 failed", "build 3"])
        self.assertEqual(self.ran.read_text(encoding="utf-8").splitlines(), ["ran", "ran"])  # the program ran after both builds
        self.assertIn("live build failed", err)

    def test_the_session_ends_with_the_status_of_the_last_build(self):
        # Quitting after a failed build ends the session with 1, as the README says of a failed build.
        status, _, _ = self.session(2, ["", "q"])
        self.assertEqual(status, 1)
        self.assertEqual(self.log.read_text(encoding="utf-8").splitlines(), ["build 1", "build 2 failed"])
        self.assertEqual(self.ran.read_text(encoding="utf-8").splitlines(), ["ran"])

    def test_a_session_that_never_fails_keeps_building_at_each_enter(self):
        status, _, _ = self.session(0, ["", "", "", "q"])
        self.assertEqual(status, 0)
        self.assertEqual(self.log.read_text(encoding="utf-8").splitlines(), ["build 1", "build 2", "build 3", "build 4"])


class ArgumentsTest(unittest.TestCase):
    def test_the_command_line(self):
        options = build.arguments(["--level", "O3", "--run", "a.rt"])
        self.assertEqual(options.level, "O3")
        self.assertEqual(options.run, "a.rt")
        self.assertEqual(build.arguments([]).level, "dev")
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit):
                build.arguments(["--run", "a.rt", "--", "echo"])
            with self.assertRaises(SystemExit):
                build.arguments(["--jobs", "0"])

    def test_a_session_is_without_prover(self):
        self.assertTrue(build.arguments(["--session"]).without_prover)


if __name__ == "__main__":
    unittest.main()
