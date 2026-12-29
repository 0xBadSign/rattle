# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""manual_tests.py: a `manual` test that nothing runs has to have a line with its reason."""
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import manual_tests as M  # noqa: E402

LISTED = "# a comment\n//tests/a:one_test | needs a loopback | run\n//tests/b:two_test | records a gotcha | red\n"


def tree(text):
    root = tempfile.mkdtemp()
    (Path(root) / "tests").mkdir()
    (Path(root) / M.LIST).write_text(text, encoding="utf-8")
    return root


# A list of exceptions of these tests' own: the real one may be empty.
LEFT_OUT = {"//tests/c:too_large": "why"}


def answers(*labels, unproved=(), left_out=tuple(LEFT_OUT), built=M.READ_IN_PART):
    said = {M.UNPROVED: {*unproved, *left_out}, M.reach.UNTESTED_CRATES: set(built)}
    return lambda expr, cwd, bazel="bazel": said.get(expr, set(labels))


class ManualTests(unittest.TestCase):
    def setUp(self):
        patch = mock.patch.object(M.reach, "LEFT_OUT", LEFT_OUT)
        patch.start()
        self.addCleanup(patch.stop)

    def test_a_list_that_agrees_with_bazel_is_quiet(self):
        self.assertEqual(M.check(tree(LISTED), answers("//tests/a:one_test", "//tests/b:two_test")), [])

    def test_a_proved_crate_that_the_whole_run_does_not_build_is_named(self):
        got = M.check(tree(LISTED), answers("//tests/a:one_test", "//tests/b:two_test", unproved=["//tests/c:crate"]))
        self.assertEqual(len(got), 1)
        self.assertIn("//tests/c:crate", got[0])
        self.assertIn("nothing proves it", got[0])

    def test_a_crate_left_out_by_name_that_is_built_again_is_named(self):
        got = M.check(tree(LISTED), answers("//tests/a:one_test", "//tests/b:two_test", left_out=[]))
        self.assertEqual(len(got), 1)
        self.assertIn("//tests/c:too_large", got[0])
        self.assertIn("take it out", got[0])

    def test_a_crate_that_only_an_errors_test_names_and_is_not_built_itself_is_named(self):
        got = M.check(tree(LISTED), answers("//tests/a:one_test", "//tests/b:two_test", built=[]))
        self.assertEqual(len(got), len(M.READ_IN_PART))
        self.assertIn(M.READ_IN_PART[0], got[0])

    def test_a_new_manual_test_with_no_line_is_named(self):
        got = M.check(tree(LISTED), answers("//tests/a:one_test", "//tests/b:two_test", "//tests/c:new_test"))
        self.assertEqual(len(got), 1)
        self.assertIn("//tests/c:new_test", got[0])
        self.assertIn("gives no reason", got[0])

    def test_a_line_for_a_target_that_left_is_named(self):
        got = M.check(tree(LISTED), answers("//tests/a:one_test"))
        self.assertEqual(len(got), 1)
        self.assertIn("//tests/b:two_test", got[0])
        self.assertIn("take the line out", got[0])

    def test_an_empty_answer_is_a_broken_query_not_a_clean_tree(self):
        got = M.check(tree(LISTED), answers())
        self.assertTrue(any("query is broken" in p for p in got))

    def test_a_line_without_a_reason_or_a_word_is_an_error_never_skipped(self):
        for bad in ("//tests/a:one_test |  | run\n", "//tests/a:one_test | why | maybe\n", "//tests/a:one_test\n", "tests/a:one_test | why | run\n"):
            got = M.check(tree(bad), answers("//tests/a:one_test"))
            self.assertTrue(any("want `//label" in p for p in got), bad)

    def test_a_label_listed_twice_is_an_error(self):
        got = M.check(tree(LISTED + "//tests/a:one_test | again | run\n"), answers("//tests/a:one_test", "//tests/b:two_test"))
        self.assertTrue(any("listed twice" in p for p in got))

    def test_part_of_an_answer_about_proofs_is_an_error_and_of_the_list_of_manual_tests_it_is_read(self):
        part = M.subprocess.CompletedProcess([], 3, "//a:x\n", "ERROR: a package did not load")
        with mock.patch.object(M.subprocess, "run", return_value=part):
            for query in (M.UNPROVED, M.reach.UNTESTED_CRATES):
                with self.assertRaises(RuntimeError):
                    M.bazel_query(query, ".")
            self.assertEqual(M.bazel_query(M.QUERY, "."), {"//a:x"})

    def test_the_query_leaves_out_what_the_whole_run_already_reaches(self):
        self.assertIn("except tests(//compiler:proved + //compiler:verdicts)", M.QUERY)
        self.assertIn('deps(//compiler:proved + //compiler:verdicts)', M.QUERY)


if __name__ == "__main__":
    unittest.main()
