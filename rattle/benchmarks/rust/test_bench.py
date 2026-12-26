#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Where bench.py lets perf write:  python3 rattle/benchmarks/rust/test_bench.py  (Linux; perf is a stand-in)."""

import os
import stat
import tempfile
import unittest
from pathlib import Path

import bench

# `perf stat -x, -o FILE -e LIST COMMAND`: writes the counters to FILE, as perf does, and runs COMMAND
PERF = """#!/bin/sh
echo "100,,instructions" > "$4"
shift 6
exec "$@"
"""


@unittest.skipUnless(hasattr(os, "wait4"), "bench.py measures with wait4")
class PerfOutput(unittest.TestCase):
    def test_a_link_at_an_old_name_is_not_written_through(self):
        with tempfile.TemporaryDirectory() as folder:
            perf, victim = Path(folder, "perf"), Path(folder, "victim")
            perf.write_text(PERF)
            perf.chmod(perf.stat().st_mode | stat.S_IXUSR)
            victim.write_text("keep")
            guessed = f"/tmp/perf.{os.getpid()}.csv"
            os.symlink(victim, guessed)
            path = os.environ["PATH"]
            os.environ["PATH"] = folder + os.pathsep + path
            try:
                result = bench.timed(["true"], perf=True)
            finally:
                os.environ["PATH"] = path
                if os.path.islink(guessed):
                    os.remove(guessed)
            self.assertEqual(victim.read_text(), "keep")
            self.assertEqual(result["perf:instructions"], 100)


if __name__ == "__main__":
    unittest.main()
