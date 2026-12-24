"""model_hardware.py: a model passes only when the processor agrees with it and every planted error is found."""
import tempfile
import unittest
from pathlib import Path

import model_hardware as m

SEEN = m.X86_PLANTS[0][3]


class Judge(unittest.TestCase):
    CLEAN = (0, "4609 forms compared in 147488 runs; 0 differ, 0 did not run")
    FOUND = (1, "DIFFERS  baseline ShiftImm Sar [49c1ff01] in 1 of 32, first at input 0: flags")

    def judge(self, clean, planted, seen=SEEN):
        return m.judge("x86", clean, planted, seen)

    def test_agreement_and_a_found_error_pass(self):
        self.assertEqual(self.judge(self.CLEAN, self.FOUND), [])

    def test_a_difference_fails(self):
        self.assertIn("differs from this processor", self.judge(self.FOUND, self.FOUND)[0])

    def test_an_error_that_is_not_found_fails(self):
        self.assertIn("did not find", self.judge(self.CLEAN, self.CLEAN)[0])

    def test_an_error_found_in_the_wrong_place_fails(self):
        self.assertIn("did not find", self.judge(self.CLEAN, (1, "DIFFERS  baseline Mov S32 [8bc6] in 1 of 32"))[0])

    def test_a_comparison_that_crashes_finds_nothing(self):
        self.assertIn("did not find", self.judge(self.CLEAN, (134, self.FOUND[1]))[0])

    def test_a_vector_shift_is_not_a_shift_of_integers(self):
        self.assertIsNone(SEEN.search("DIFFERS  optimizing ShiftLanes Shl W32 [c5f172f101]"))


class Portions(unittest.TestCase):
    def test_a_portion_keeps_line_numbers_and_leaves_out_the_rest(self):
        with tempfile.TemporaryDirectory() as folder:
            forms = Path(folder) / "in.tsv"
            forms.write_text("a\t00\tcompare\nb\t01\tcompare\nc\t02\tcompare\nd\t03\tit has no bytes\n", encoding="utf-8")
            work = Path(folder) / "out"
            work.mkdir()
            lines = m.portion(forms, work, (1, 2)).read_text(encoding="utf-8").split("\n")
            self.assertEqual([line.split("\t")[2] for line in lines[:4]],
                             ["outside the portion 1/2", "compare", "outside the portion 1/2", "it has no bytes"])

    def test_no_portion_is_the_whole_list(self):
        self.assertEqual(m.portion(Path("forms.tsv"), Path("."), None), Path("forms.tsv"))


@unittest.skipUnless((m.ROOT / "x86-model/x86-compare").exists(), "ci_controls.py runs a copy of .github/ alone")
class Sources(unittest.TestCase):
    def test_every_plant_finds_its_line_once(self):
        for file, old, new, _ in m.X86_PLANTS:
            text = (m.ROOT / file).read_text(encoding="utf-8")
            self.assertNotEqual(m.plant(text, old, new), text, file)


if __name__ == "__main__":
    unittest.main()
