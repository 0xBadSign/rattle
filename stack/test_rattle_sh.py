#!/usr/bin/env python3
"""rattle.sh fails when a crate that was asked for is not built. Run: python3 -B stack/test_rattle_sh.py

A stand-in takes the place of the compiler: it refuses the crate named in REFUSE and accepts every other."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "rattle.sh"
STAND_IN = """#!/bin/sh
while [ $# -gt 0 ]; do
  [ "$1" = --crate-name ] && [ "$2" = "$REFUSE" ] && { echo "error: refused by the stand-in"; exit 1; }
  shift
done
"""


class Blocked(unittest.TestCase):
    def test_a_crate_blocked_by_one_below_fails_the_run(self):
        with tempfile.TemporaryDirectory() as folder:
            package = Path(folder, "package")
            (package / "std").mkdir(parents=True)
            (package / "std" / "std.rti").touch()
            compiler = package / "rattle"
            compiler.write_text(STAND_IN, newline="\n")
            compiler.chmod(0o755)
            env = dict(os.environ, REFUSE="runtime", STACK_OUT=str(Path(folder, "out")))
            run = subprocess.run(["bash", str(SCRIPT), str(package), "server"], env=env, capture_output=True, text=True)
            self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
            self.assertIn("ERROR: server: not built, since runtime does not build: error: refused by the stand-in", run.stdout)
            self.assertNotIn("everything is as listed", run.stdout)


if __name__ == "__main__":
    unittest.main()
