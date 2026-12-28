#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests of step_memory.py: python3 -B tools/ci/test_step_memory.py"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import step_memory  # noqa: E402

OUT = "bazel-out/k8-fastbuild/bin/tests/dialect/moves/moves.theorem"
# As Bazel 9.3.1 prints it, with the lines that aren't read cut.
AQUERY = f"""action 'Checking the theorem of //tests/dialect/moves:moves'
  Mnemonic: RattleTheorem
  Target: //tests/dialect/moves:moves
  Configuration: k8-fastbuild
  Execution platform: @@platforms//host:host
  Outputs: [{OUT}, {OUT}.cache]
  ExecutionInfo: {{cpu:1: , resources:memory:1300: }}

action 'Checking the verdict of //tests/dialect/moves:moves'
  Mnemonic: RattleVerdict
  Target: //tests/dialect/moves:moves
  Outputs: [{OUT.replace("theorem", "verdict")}]
  ExecutionInfo: {{cpu:1: , resources:memory:1500: }}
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
        self.assertAlmostEqual(step_memory.peak_of("Name:\trattle\nVmHWM:\t 1000000 kB\nVmRSS:\t 5 kB\n"), 1024.0)
        self.assertEqual(step_memory.peak_of("Name:\trattle\nState:\tZ (zombie)\n"), 0)

    def test_the_reservations_of_each_output(self):
        found = step_memory.reservations(AQUERY)
        self.assertEqual(found[OUT], ("//tests/dialect/moves:moves", 1300))
        self.assertEqual(found[OUT.replace("theorem", "verdict")], ("//tests/dialect/moves:moves", 1500))


class Judging(unittest.TestCase):
    def setUp(self):
        self.reserved = step_memory.reservations(AQUERY)

    def test_a_step_within_its_reservation_passes(self):
        lines, wrong = step_memory.report({("theorem", OUT): 1300}, self.reserved)
        self.assertEqual(wrong, 0, lines)

    def test_a_step_above_it_is_named_with_the_figure_to_set(self):
        lines, wrong = step_memory.report({("theorem", OUT): 1301}, self.reserved)
        self.assertEqual(wrong, 1)
        self.assertIn("//tests/dialect/moves:moves: its theorem took 1301 MB and reserves 1300. Set proof_megabytes = 1600", "\n".join(lines))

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
        self.process(7, words, 2_000_000)
        watch.look()
        self.process(7, words, 1_000_000)
        watch.look()
        self.assertEqual(watch.peaks, {("theorem", OUT): 2048.0})

    def test_a_step_of_another_bazel_is_not_ours(self):
        watch = step_memory.Watch(self.base, self.proc)
        self.process(8, ["bin/rattle", "theorem", "--output", OUT], 5, cwd=self.folder.name)
        watch.look()
        self.assertEqual(watch.peaks, {})


if __name__ == "__main__":
    unittest.main()
