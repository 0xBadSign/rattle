#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests of step_memory.py: python3 -B tools/ci/test_step_memory.py"""
import contextlib
import io
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import step_memory  # noqa: E402

OUT = "bazel-out/k8-fastbuild/bin/tests/dialect/moves/moves.theorem"
# As Bazel 9.3.1 prints it for //tests/dialect/moves:moves with the rules on main, with the lines that aren't read
# cut: the theorem reserves 3520, the 80 % of the figure 4400 the rules measured for it, and the verdict 4000 of 5000.
AQUERY = f"""action 'Checking the theorem of //tests/dialect/moves:moves'
  Mnemonic: RattleTheorem
  Target: //tests/dialect/moves:moves
  Configuration: k8-fastbuild
  Execution platform: @@platforms//host:host
  Outputs: [{OUT}, {OUT}.cache]
  ExecutionInfo: {{cpu:1: , resources:memory:3520: }}

action 'Checking the verdict of //tests/dialect/moves:moves'
  Mnemonic: RattleVerdict
  Target: //tests/dialect/moves:moves
  Outputs: [{OUT.replace("theorem", "verdict")}]
  ExecutionInfo: {{cpu:1: , resources:memory:4000: }}
"""


class Reading(unittest.TestCase):
    def test_a_step_is_known_by_its_command_line(self):
        words = ["bazel-out/k8-fastbuild/bin/rattle", "theorem", "--crate-name", "moves", "--output", OUT, "src/main.rs", ""]
        self.assertEqual(step_memory.step_of(words), ("theorem", OUT))
        self.assertEqual(step_memory.step_of(["bash", "bazel/step_cache.sh"] + words), ("theorem", OUT))

    def test_another_command_is_no_step(self):
        for words in [["grep", "theorem", "--output", "x"], ["bin/rattle", "object", "--output", "x"], ["bin/rattle", "theorem"], [""],
                      ["bin/rattle", "theorem", "--output"]]:
            self.assertIsNone(step_memory.step_of(words), words)

    def test_the_peak_is_in_megabytes(self):
        # Bazel counts memory in units of 1024 * 1024 bytes and VmHWM is in kB, so 1048576 kB is 1024 of them.
        self.assertAlmostEqual(step_memory.peak_of("Name:\trattle\nVmHWM:\t 1048576 kB\nVmRSS:\t 5 kB\n"), 1024.0)
        self.assertEqual(step_memory.peak_of("Name:\trattle\nState:\tZ (zombie)\n"), 0)

    def test_the_reservations_of_each_output(self):
        found = step_memory.reservations(AQUERY)
        self.assertEqual(found[OUT], ("//tests/dialect/moves:moves", 3520))
        self.assertEqual(found[OUT.replace("theorem", "verdict")], ("//tests/dialect/moves:moves", 4000))


class Judging(unittest.TestCase):
    def setUp(self):
        self.reserved = step_memory.reservations(AQUERY)

    def test_a_step_within_its_figure_passes(self):
        # The rules reserve 80 % of the figure, so a step may take more than it reserves and still be within the
        # figure 4400 the rules measured for this theorem: 4000 MB is no fault.
        lines, wrong = step_memory.report({("theorem", OUT): 4000}, self.reserved)
        self.assertEqual(wrong, 0, lines)

    def test_a_step_above_its_figure_is_named_with_the_figure_to_set(self):
        lines, wrong = step_memory.report({("theorem", OUT): 4500}, self.reserved)
        self.assertEqual(wrong, 1)
        self.assertIn("//tests/dialect/moves:moves: its theorem took 4500 MB, above the 4400 MB figure the rules "
                      "measured for it (it reserves 3520). Set proof_megabytes = 5400.", "\n".join(lines))

    def test_the_remedy_of_a_contracts_step_names_proofs_bzl(self):
        # proof_megabytes does not reach a contracts or typing step of a large crate, so the remedy says so instead
        # of sending its reader back to the same failure.
        reserved = {"c.out": ("//library/big:big", 6000)}
        lines, wrong = step_memory.report({("contracts", "c.out"): 8000}, reserved)
        self.assertEqual(wrong, 1)
        self.assertIn("a large crate's contracts takes its figure from proofs.bzl", "\n".join(lines))

    def test_a_step_that_no_reservation_is_known_of_does_not_pass(self):
        lines, wrong = step_memory.report({("theorem", "elsewhere"): 1}, self.reserved)
        self.assertEqual(wrong, 1, lines)


@unittest.skipUnless(os.name == "posix", "the paths are Linux's")
class Watching(unittest.TestCase):
    """On a made-up /proc."""

    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.proc, self.base = self.folder.name + "/proc", os.path.realpath(self.folder.name) + "/base"
        os.makedirs(self.base + "/execroot")
        os.makedirs(self.proc + "/self")

    def process(self, pid, words, kilobytes, cwd=None):
        folder = f"{self.proc}/{pid}"
        os.makedirs(folder, exist_ok=True)
        with open(folder + "/cmdline", "w") as f:
            f.write("\0".join(words) + "\0")
        with open(folder + "/status", "w") as f:
            f.write(f"VmHWM:\t{kilobytes} kB\n")
        if not os.path.lexists(folder + "/cwd"):
            os.symlink(cwd or self.base + "/execroot", folder + "/cwd")

    def test_the_highest_value_of_a_step_is_kept(self):
        watch, words = step_memory.Watch(self.base, self.proc), ["bin/rattle", "theorem", "--output", OUT]
        self.process(7, ["bash"], 1)
        watch.look()
        self.assertEqual(watch.peaks, {})
        self.process(7, words, 2_097_152)
        watch.look()
        self.process(7, words, 1_048_576)
        watch.look()
        self.assertEqual(watch.peaks, {("theorem", OUT): 2048.0})

    def test_a_step_of_another_bazel_is_not_ours(self):
        watch = step_memory.Watch(self.base, self.proc)
        self.process(8, ["bin/rattle", "theorem", "--output", OUT], 5, cwd=self.folder.name)
        watch.look()
        self.assertEqual(watch.peaks, {})


@unittest.skipUnless(sys.platform.startswith("linux"), "main() reads /proc and needs Linux")
class Running(unittest.TestCase):
    """main() with a stand-in for bazel: the exit status follows the build, and the report's words come out."""

    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.root = os.path.realpath(self.folder.name)
        self.base = self.root + "/base"
        os.makedirs(self.base)
        self.code = self.root + "/code"
        with open(self.root + "/bazel", "w") as f:
            f.write(f"""#!/bin/sh
case "$1" in
  info) echo {self.base} ;;
  build) exit $(cat {self.code}) ;;
  aquery) cat {self.root}/aquery.txt ;;
esac
""")
        os.chmod(self.root + "/bazel", 0o755)
        with open(self.root + "/aquery.txt", "w") as f:
            f.write(AQUERY)
        with open(self.code, "w") as f:
            f.write("0")

    def run_main(self):
        old = sys.argv
        sys.argv = ["step_memory.py", "--bazel", self.root + "/bazel", "//tests/dialect/moves:moves"]
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                step_memory.main()
        except SystemExit as exit_:
            return exit_.code
        finally:
            sys.argv = old
        return 0

    def test_a_build_that_passes_with_no_step_exits_zero(self):
        self.assertEqual(self.run_main(), 0)

    def test_a_build_that_fails_fails_the_run(self):
        with open(self.code, "w") as f:
            f.write("3")
        self.assertEqual(self.run_main(), 3)


if __name__ == "__main__":
    unittest.main()
