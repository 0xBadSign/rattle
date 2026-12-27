# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks of the Rust comparison that need neither compiler."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


class Inputs(unittest.TestCase):
    def test_generated_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run([sys.executable, "-B", str(HERE / "gen.py"), tmp, "0.00001"], check=True)
            logs = (Path(tmp) / "lz77.in").read_bytes().splitlines()
            self.assertEqual(len(logs), 4)
            for i, line in enumerate(logs):
                self.assertRegex(line, rb"^%d GET /\S+ HTTP/1\.1 (200|304|404) \d+$" % i)
            paths = (Path(tmp) / "glob_match.in").read_text(encoding="ascii").splitlines()
            self.assertEqual(len(paths), 6)
            for i, path in enumerate(paths):
                self.assertRegex(path, r"^[a-z]+/%d[/.]" % i)
