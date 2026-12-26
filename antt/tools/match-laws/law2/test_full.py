# SPDX-License-Identifier: Apache-2.0
"""Run in this folder: python -m unittest test_full"""
import os
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


@unittest.skipIf(os.name == "nt", "full.sh and its links need a Unix system")
class Full(unittest.TestCase):
    def test_a_linked_set_is_not_written_into(self):
        with tempfile.TemporaryDirectory() as d:
            work, outside = os.path.join(d, "work"), os.path.join(d, "outside")
            os.makedirs(os.path.join(work, "old"))
            for side in "ve":
                os.makedirs(os.path.join(outside, side))
                os.symlink(os.path.join(outside, side), os.path.join(work, "old", side))
            open(os.path.join(work, "old", "meta.json"), "w").close()
            ran = subprocess.run(
                ["bash", os.path.join(HERE, "full.sh"), work, "old", "run", "true"],
                capture_output=True,
            )
            self.assertNotEqual(ran.returncode, 0)
            self.assertEqual(os.listdir(os.path.join(outside, "v")), [])


if __name__ == "__main__":
    unittest.main()
