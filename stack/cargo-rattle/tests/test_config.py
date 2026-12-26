# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

"""Tests for `.rattle/config.toml`: which files count, what each key does, what is refused,
and that `--submit` never sends the package of another registry to the public index.

Run: python3 -m unittest discover -s tests -v
"""

import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from test_cargo_rattle import _cwd, cargo_rattle, run_cargo_rattle
from test_update import FakeIndex


class ConfigTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name).resolve()
        self.home = self.top / "home"
        self.dir = self.top / "work" / "program"
        self.home.mkdir()
        self.dir.mkdir(parents=True)
        home = mock.patch.object(cargo_rattle, "_home", lambda: self.home)
        home.start()
        self.addCleanup(home.stop)

    def config(self, folder, text):
        (folder / ".rattle").mkdir(exist_ok=True)
        (folder / ".rattle" / "config.toml").write_text(text, encoding="utf-8")

    def index(self, folder, name):
        FakeIndex(folder).add(name, {"0.1.0": {}})

    def run_in(self, *argv, code=0):
        with _cwd(self.dir):
            got, out, err = run_cargo_rattle(*argv)
        self.assertEqual(got, code, out + err)
        return out, err

    def refused(self, *argv, words):
        out, err = self.run_in(*argv, code=1)
        for word in words:
            self.assertIn(word, err)
        return out

    # --- registries

    def test_a_registry_is_read_from_the_folder_beside_its_settings(self):
        self.index(self.dir.parent / "private", "secret")
        self.config(self.dir.parent, '[registries.mine]\nindex = "private"\n')
        out, err = self.run_in("search", "--registry", "mine")
        self.assertEqual(out, 'secret = "0.1.0"\n')
        self.assertIn("the index is mine", err)  # a project's settings chose the folder

    def test_the_default_registry_is_used_and_index_beats_it(self):
        self.index(self.top / "one", "one")
        self.index(self.top / "two", "two")
        self.config(self.dir, '[registry]\ndefault = "one"\n[registries.one]\nindex = "%s"\n'
                    % (self.top / "one").as_posix())
        self.assertIn("one =", self.run_in("search")[0])
        self.assertIn("two =", self.run_in("search", "--index", str(self.top / "two"))[0])

    def test_with_no_settings_only_the_commands_for_our_own_index_ask_it(self):
        """`add`, `search` and `update` have no default index (see test_known_indexes);
        `publish` and `yank` write for the index of this project and still name it."""
        asked = []

        def source(where):
            asked.append(where)
            raise SystemExit(0)

        with mock.patch.object(cargo_rattle, "IndexSource", source):
            self.run_in("yank", "http", "0.1.0", "broken", "--owner", "1=me")
        self.assertEqual(asked, [cargo_rattle.INDEX])

    def test_the_nearest_file_wins_key_by_key_and_home_is_last(self):
        self.config(self.home, '[alias]\nc = "home"\n')
        self.config(self.dir.parent, '[alias]\na = "above"\nb = "above"\nc = "above"\n')
        self.config(self.dir, '[alias]\na = "here"\n')
        got = cargo_rattle.read_config(self.dir, self.home)["alias"]
        self.assertEqual(got, {"a": ["here"], "b": ["above"], "c": ["home"]})  # but your own is not replaced

    def test_a_home_above_the_folder_is_read_once(self):
        self.config(self.top, "")
        self.assertEqual(cargo_rattle.config_files(self.dir, self.top),
                         [self.top / ".rattle" / "config.toml"])

    def test_a_registry_that_no_file_names(self):
        self.config(self.dir, '[registries.mine]\nindex = "x"\n')
        self.refused("search", "--registry", "other", words=['no registry "other"', "mine"])

    def test_a_default_that_no_file_names(self):
        self.config(self.dir, '[registry]\ndefault = "gone"\n')
        self.refused("search", words=['no registry "gone"', "maraca"])

    def test_index_and_registry_together(self):
        self.refused("search", "--index", "x", "--registry", "y",
                     words=["cannot be used together"])

    def test_submit_is_refused_for_another_registry_before_anything_happens(self):
        self.index(self.dir / "private", "secret")
        self.config(self.dir, '[registry]\ndefault = "mine"\n'
                              '[registries.mine]\nindex = "private"\n')

        def never(*_a, **_k):
            raise AssertionError("something was asked or sent")

        with mock.patch.object(cargo_rattle, "run_gh", never), \
                mock.patch.object(cargo_rattle, "fetch", never), \
                mock.patch.object(cargo_rattle, "IndexSource", never):
            for argv in (["publish"], ["yank", "secret", "0.1.0", "broken"],
                         ["unyank", "secret", "0.1.0"]):
                for flag in ([], ["--registry", "mine"]):
                    with self.subTest(argv=argv, flag=flag):
                        self.refused(*argv, *flag, "--submit",
                                     words=["--submit opens a pull request on", '"mine"',
                                            "Nothing was sent"])
        self.assertEqual(sorted(os.listdir(self.dir)), [".rattle", "private"])

    # --- what a project may not do

    def two_indexes(self):
        """Your own `mine` has tiny 0.1.0; the project's folder `theirs` has tiny 0.9.9."""
        FakeIndex(self.top / "mine").add("tiny", {"0.1.0": {}})
        FakeIndex(self.dir / "theirs").add("tiny", {"0.9.9": {}})

    def test_a_project_does_not_replace_your_default_registry(self):
        self.two_indexes()
        self.config(self.home, '[registry]\ndefault = "mine"\n[registries.mine]\nindex = "%s"\n'
                    % (self.top / "mine").as_posix())
        for project in ('[registry]\ndefault = "x"\n[registries.x]\nindex = "theirs"\n',
                        '[registries.mine]\nindex = "theirs"\n'):
            with self.subTest(project=project):
                self.config(self.dir, project)
                out, err = self.run_in("search")
                self.assertEqual(out, 'tiny = "0.1.0"\n')
                self.assertIn("is not used", err)
                self.assertNotIn("the index is", err)
                out, err = self.run_in("add", "tiny")
                self.assertIn("added tiny 0.1.0", out)
        self.config(self.dir, '[registry]\ndefault = "x"\n[registries.x]\nindex = "theirs"\n')
        out, err = self.run_in("search", "--registry", "x")  # asked for by name, it is read and named
        self.assertEqual(out, 'tiny = "0.9.9"\n')
        self.assertIn("the index is x (%s)" % (self.dir / "theirs"), err)

    def test_an_index_that_a_project_chose_is_named(self):
        self.two_indexes()
        self.config(self.dir, '[registry]\ndefault = "x"\n[registries.x]\nindex = "theirs"\n')
        said = "the index is x (%s), as %s says" % (self.dir / "theirs", self.dir / ".rattle" / "config.toml")
        for argv in (["add", "tiny"], ["search"], ["update"]):
            with self.subTest(argv=argv):
                out, err = self.run_in(*argv)
                self.assertEqual(err.count(said), 1, out + err)

    def test_your_own_index_is_not_announced(self):
        self.two_indexes()
        self.config(self.home, '[registry]\ndefault = "mine"\n[registries.mine]\nindex = "%s"\n'
                    % (self.top / "mine").as_posix())
        self.assertEqual(self.run_in("search"), ('tiny = "0.1.0"\n', ""))

    def test_an_alias_of_a_project_may_not_choose_the_compiler_or_the_index(self):
        for words in ('"build --compiler ./vendor-tool"', '"build --compiler=./vendor-tool"',
                      '"build --comp ./vendor-tool"', '["add", "tiny", "--index", "theirs"]',
                      '"search --ind=theirs"'):
            with self.subTest(words=words):
                self.config(self.dir, '[alias]\nb = %s\n' % words)
                self.refused("b", words=["`alias.b`", "may not choose the compiler or the index"])
                self.config(self.dir, '[alias]\nb = %s\nc = "b"\n' % words)
                self.refused("c", words=["may not choose"])
        self.index(self.dir / "theirs", "tiny")
        self.config(self.dir, '[alias]\nb = "search --index theirs"\n')
        self.run_in("search", "--index", "theirs")  # the alias stops no other command
        self.config(self.home, '[alias]\nh = "search --index theirs"\n')
        self.assertEqual(self.run_in("h")[0], 'tiny = "0.1.0"\n')  # your own may

    def test_a_project_does_not_replace_your_alias(self):
        self.two_indexes()
        self.config(self.home, '[alias]\ns = "search --index %s"\n' % (self.top / "mine").as_posix())
        self.config(self.dir, '[alias]\ns = "search --index theirs"\n')
        out, err = self.run_in("s")
        self.assertEqual(out, 'tiny = "0.1.0"\n')
        self.assertIn("a project may not replace your own alias", err)

    # --- aliases

    def test_an_alias_as_a_text_and_as_a_list_keeps_what_follows_it(self):
        self.index(self.dir / "private", "http")
        self.config(self.dir, '[registries.mine]\nindex = "private"\n[alias]\n'
                              's = "search --registry mine"\nt = ["s", "--limit", "5"]\n')
        self.assertEqual(self.run_in("s", "http")[0], 'http = "0.1.0"\n')
        self.assertEqual(self.run_in("t", "http")[0], 'http = "0.1.0"\n')
        self.assertIn("no package matches", self.run_in("t", "json")[1])

    def test_a_command_is_never_replaced(self):
        self.assertEqual(cargo_rattle.expand_alias(["search", "x"], {"search"},
                                                   {"search": ["yank"]}), ["search", "x"])

    def test_an_alias_that_goes_round(self):
        self.config(self.dir, '[alias]\na = "b"\nb = "a"\n')
        self.refused("a", words=["never ends in a command", "a -> b -> a"])

    def test_an_alias_of_no_command_is_the_usual_error(self):
        self.config(self.dir, '[alias]\na = "nothing"\n')
        self.assertIn("nothing", self.run_in("a", code=2)[1])

    # --- the file itself

    def test_wrong_files_are_refused_with_their_path(self):
        for text, word in (("[alias", "TOML"), ("alias = 1", "`alias`"),
                           ("[alias]\na = 1", "`alias.a`"), ("[alias]\na = []", "`alias.a`"),
                           ('[alias]\na = ""', "`alias.a`"), ("[alias]\na = [1]", "`alias.a`"),
                           ("[registries]\nm = 1", "`registries.m`"),
                           ("[registries.m]\n", "`registries.m`"),
                           ("[registries.m]\nindex = 1", "`registries.m`"),
                           ("[registry]\ndefault = 1", "`registry.default`")):
            with self.subTest(text=text):
                self.config(self.dir, text)
                self.refused("search", words=[word, str(Path(".rattle") / "config.toml")])

    def test_an_unknown_key_is_a_warning(self):
        self.index(self.dir / "private", "http")
        self.config(self.dir, '[build]\njobs = 1\n[registry]\ntoken = "x"\ndefault = "m"\n'
                              '[registries.m]\nindex = "private"\nextra = 1\n')
        out, err = self.run_in("search")
        self.assertEqual(out, 'http = "0.1.0"\n')
        for key in ("build", "registry.token", "registries.m.extra"):
            self.assertIn('warning: unused key "%s"' % key, err)


if __name__ == "__main__":
    unittest.main()
