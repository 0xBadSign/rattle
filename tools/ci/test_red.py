# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests of tools/ci/red.py that need no network: the logs are excerpts of real ones (work/evidence/r/logs), saved here.

Each case plants a form of failure in a log and asks what the reader and the report make of it: what is named, what is
left out, and what command would repeat it. No command is run; `commands` only builds them."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import red  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]


def reading(log, job="this log"):
    return red.read(log, job)


class Bazel(unittest.TestCase):
    def test_a_failed_theorem_is_the_cause_and_its_tests_follow(self):
        log = """ERROR: /home/runner/work/rattle/rattle/rattle/compiler/cli/BUILD.bazel:8:15: Checking the theorem of //compiler/cli:cli failed: (Exit 1): rattle failed: error executing RattleTheorem command
  error: `disk-write_executable_bytes` has goals that its tactic doesn't prove
   --> compiler/cli/rattle/src/build/incremental.rt:62:10
//compiler/cli:cli_test                                         FAILED TO BUILD
"""
        got = reading(log, "Rattle proofs, shard 1 of 16")
        self.assertEqual([f.kind for f in got.failures], ["theorem"])
        self.assertEqual(got.failures[0].name, "//compiler/cli:cli")
        self.assertIn("compiler/cli/rattle/src/build/incremental.rt:62:10", "\n".join(got.failures[0].why))
        self.assertEqual(got.unbuilt, ["//compiler/cli:cli_test"])

    def test_a_test_that_only_failed_once_is_flaky_and_is_not_the_cause(self):
        log = """ERROR: /home/runner/work/rattle/rattle/rattle/compiler/cli/BUILD.bazel:8:15: Checking the theorem of //compiler/cli:cli failed: (Exit 1): rattle failed
  error: real fault
//tests/prover:edited_test                       FLAKY in 1 out of 2 in 46.3s (failed on the first try, passed on the second)
"""
        got = reading(log)
        self.assertEqual([f.kind for f in got.failures], ["theorem"])
        self.assertEqual(list(got.flaky), ["//tests/prover:edited_test"])
        whole = red.joined([got])
        self.assertNotIn("//tests/prover:edited_test", [f.name for f in whole.failures])

    def test_times_colours_hidden_blocks_and_clean_up_are_not_read(self):
        log = ("2026-12-27T10:00:00.1234567Z \x1b[31mERROR: /r/r/BUILD:1:2: Checking the theorem of //x:y failed: (Exit 1)\x1b[0m\n"
               "  error: fault\n##[group]\nERROR: /r/BUILD:9:9: Checking the theorem of //evil:bad failed: (Exit 1)\n##[endgroup]\n"
               "Post job cleanup.\nERROR: /r/BUILD:3:3: Checking the theorem of //after:cleanup failed: (Exit 1)\n")
        got = reading(log)
        self.assertEqual([f.name for f in got.failures], ["//x:y"])

    def test_a_test_that_ran_and_failed_has_its_output_as_the_reason(self):
        log = """//tests/dialect/panic_thread:panic_thread_test          FAILED in 1 out of 1 in 2.0s
==================== Test output for //tests/dialect/panic_thread:panic_thread_test:
thread 'main' panicked at src/main.rt:3:5: attempt to add with overflow
================================================================================
"""
        got = reading(log)
        self.assertEqual([f.kind for f in got.failures], ["test"])
        self.assertIn("panicked at", " ".join(got.failures[0].why))

    def test_a_machine_that_broke_off_is_not_a_fault_of_the_code(self):
        for line in ("##[error]The runner has received a shutdown signal. This can happen when the runner service is stopped.",
                     "##[error]The job exceeded the maximum execution time. Please check your job's timeout."):
            got = reading(line)
            self.assertEqual([f.kind for f in got.failures], ["machine"], line)
            self.assertEqual(red.judge(got.failures[0], [], None)[0], "the machine")

    def test_ci_ok_red_without_a_job_is_named(self):
        got = reading("##[error]Process completed with exit code 1.\n", "ci-ok")
        self.assertEqual([f.kind for f in got.failures], ["gate"])

    def test_a_name_from_a_log_that_is_not_a_name_reaches_no_command(self):
        # A crafted "label" that is not of the shape must not be read as one at all.
        got = reading("ERROR: /r/BUILD:1:1: Checking the theorem of //x:$(rm -rf /) failed: (Exit 1)\n  error: fault\n")
        self.assertEqual([f.kind for f in got.failures], ["other"])

    def test_labels_of_another_workspace_keep_it(self):
        log = """tests shard 6/12: 23 target(s) of tests, about 12 s
ERROR: /r/tests/BUILD:2:2: Checking the theorem of //tests/dialect/x:x failed: (Exit 1)
  error: fault
"""
        got = reading(log)
        self.assertEqual(got.failures[0].where, "tests")


class CheckPy(unittest.TestCase):
    def test_a_step_with_named_tests_names_the_tests(self):
        log = """FAILED   tests-ci (118 s)
    FAIL: test_x (test_steps.Threads.test_x)
    ----------------------------------------------------------------------
    Traceback (most recent call last):
      File "tools/ci/test_steps.py", line 12, in test_x
    AssertionError: 3 != 4
    ----------------------------------------------------------------------
    FAILED (failures=1)
    run it alone: python3 tools/check.py --only tests-ci
"""
        got = reading(log, "Repository scripts")
        self.assertEqual([(f.kind, f.name) for f in got.failures], [("python", "test_steps.Threads.test_x")])

    def test_a_step_without_named_tests_is_the_step(self):
        log = "FAILED   tests-fuzz (127 s)\n    error: boom\n    run it alone: python3 tools/check.py --only tests-fuzz\n"
        got = reading(log)
        self.assertEqual([(f.kind, f.name) for f in got.failures], [("step", "tests-fuzz")])


class Controls(unittest.TestCase):
    def test_a_planted_bug_that_was_not_caught_names_the_crate_and_the_tests(self):
        log = """FAIL stack/http/head.rs: planted a wrong length
 -> test_head, test_lengths
"""
        got = reading(log, "Stack controls")
        self.assertEqual([(f.kind, f.name) for f in got.failures],
                         [("control", "stack/http/head.rs -> test_head, test_lengths")])

    def test_a_stack_crate_whose_tests_failed(self):
        log = """FAILED   stack-tests (420 s)
    == json
    thread 'main' panicked at 'assertion failed'
    test result: FAILED. 3 passed; 1 failed
    run it alone: python3 tools/check.py --only stack-tests
"""
        got = reading(log)
        self.assertEqual([(f.kind, f.name) for f in got.failures], [("stack", "json")])


class Commands(unittest.TestCase):
    def commands(self, failures):
        return red.commands(failures, ROOT)

    def test_a_theorem_is_repeated_alone_through_its_target(self):
        f = red.Failure("theorem", "//compiler/antt:antt", "rattle", ["error: fault"])
        texts = [c.text() for c in self.commands([f])]
        self.assertTrue(any("antt_test" in t and "bazel" in t for t in texts), texts)

    def test_a_crate_without_a_theorem_test_is_rechecked_with_its_dev_target(self):
        f = red.Failure("theorem", "//compiler/cli/rattle:rattle.crate", "rattle", ["error: fault"])
        texts = [c.text() for c in self.commands([f])]
        self.assertTrue(any("rattle.dev" in t for t in texts), texts)

    def test_no_shell_anywhere_and_names_checked(self):
        f = red.Failure("test", "//tests/dialect/x:x_test", "tests", ["error: fault"])
        for c in self.commands([f]):
            self.assertIsInstance(c.argv, list)
            for word in c.argv:
                self.assertNotRegex(word, r"[;&|`$><\n\r'\"\\]", word)

    def test_a_name_that_is_not_a_name_does_not_reach_a_command(self):
        with self.assertRaises(ValueError):
            self.commands([red.Failure("test", "//x:$(rm -rf /)", "rattle", ["error: fault"])])

    def test_two_failures_of_one_workspace_one_command(self):
        first = red.Failure("test", "//tests/a:a_test", "rattle", ["error: one"])
        second = red.Failure("test", "//tests/b:b_test", "rattle", ["error: two"])
        got = [c for c in self.commands([first, second]) if c.argv[:2] == ["bazel", "test"]]
        self.assertEqual(len(got), 1)
        self.assertIn("//tests/a:a_test", got[0].argv)
        self.assertIn("//tests/b:b_test", got[0].argv)


class WhoseFault(unittest.TestCase):
    def test_a_failure_other_changes_have_too_is_the_base(self):
        f = red.Failure("theorem", "//x:y", "rattle", ["error: fault"])
        others = {red.sign_of(f): [(123, "mac-case-runfiles")]}
        who, why = red.judge(f, [], others)
        self.assertEqual(who, "the base")
        self.assertIn("123", why)

    def test_a_change_that_touches_the_named_file_is_open(self):
        f = red.Failure("test", "//compiler/cli/tests/recursion:rattle_test", "rattle",
                        ["error: fault", "   --> compiler/cli/tests/recursion/main.rt:2:2"])
        who, why = red.judge(f, ["compiler/cli/tests/recursion/main.rt"], {red.sign_of(f): [(1, "b")]})
        self.assertEqual(who, "open")

    def test_without_others_a_file_of_the_change_makes_it_the_change(self):
        f = red.Failure("test", "//x:y_test", "rattle", ["error: fault", "   --> stack/http/head.rs:1:1"])
        who, _ = red.judge(f, ["stack/http/head.rs"], None)
        self.assertEqual(who, "the change")

    def test_the_same_verdict_for_several_failures_is_said_once(self):
        rows = red.group_verdicts([("the base", "runs 1"), ("the base", "runs 1"), ("the change", "it touches x")])
        self.assertEqual(rows, [["the base", "runs 1", 2], ["the change", "it touches x", 1]])


if __name__ == "__main__":
    unittest.main()
