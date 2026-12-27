# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks of the benchmark driver without building the programs."""
import os
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench


class Driver(unittest.TestCase):
    @patch.object(bench, "environment", return_value={"perf_counters_usable": {}})
    def setUp(self, environment):
        from argparse import Namespace
        self.driver = bench.Bench(Namespace(pkg=".", work=".", only="csv_sales", pin=True))

    def compare(self, a, b, status=0):
        results = [subprocess.CompletedProcess([], status, out) for out in (a, b)]
        with patch.object(subprocess, "run", side_effect=results) as run:
            self.driver.compare_outputs("build", ["rustc-release", "rattle-O3"], "small", self.driver.programs)
        self.assertFalse(run.call_args.kwargs.get("text"))

    def test_stdout_must_match_byte_for_byte(self):
        with self.assertRaises(SystemExit):
            self.compare(b"1\n", b"1\r\n")
        with self.assertRaises(SystemExit):
            self.compare(b"", b"", status=1)
        self.compare(b"1\n", b"1\n")
        self.assertEqual(self.driver.res["outputs"], {"build/csv_sales": "1\n"})
