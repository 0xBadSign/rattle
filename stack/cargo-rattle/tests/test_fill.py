#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""What fill.py reads and writes, with no prover. That a guess is right or wrong is the prover's to say."""
import importlib.util
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("fill", HERE / "fill.py" if (HERE / "fill.py").is_file() else HERE.parent / "fill.py")
fill = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fill)

LARGEST = """ghost { from native.List use get_elem? };

pub fn largest(numbers: &[i32]) -> Option<i32>
    ensures no_larger { (most n : ℤ) (i : ℕ) → result ≡ Some most → get_elem? numbers.now i ≡ Some n → n ≤ℤ most }
{
    let mut most = numbers[0];
    for &n in numbers {
        if n > most {
            most = n; // not `}` here
        }
    }
    Some(most)
}
"""

COUNT = """pub fn count_words(text: &str) -> usize
    ensures { result ≡ specs.word_count text.now }
{
    let mut count = 0;
    let mut in_word = false;
    for byte in text.bytes() {
        if !in_word { count += 1; }
        in_word = byte != b' ';
    }
    count
}
"""

SPECS = """abbrev pub words_starting : (in_word : Bool) (text : List ℕ) → ℕ
words_starting _ [] = 0
words_starting in_word (byte ∷ rest) = words_starting true rest

abbrev pub word_count : (text : List ℕ) → ℕ
word_count text = words_starting false text
"""


def one(source):
    f = next(fill.functions(source))
    return f, next(fill.loops(f))


class Fill(unittest.TestCase):
    def test_the_contract_is_said_of_what_the_loop_has_passed(self):
        f, loop = one(LARGEST)
        self.assertEqual((loop.name, loop.kind, loop.list), ("n", "for", "now.args.numbers.now"))
        said = fill.candidates(f, loop, {})
        self.assertIn("(n : ℤ) (i : ℕ) → i < (length now.args.numbers.now - length now.n-iterator) → "
                      "get_elem? now.args.numbers.now i ≡ Some n → n ≤ℤ now.most", said)

    def test_a_premise_that_the_value_decides_is_gone(self):
        self.assertEqual(fill.decided("(i : ℕ) (most : ℤ) → (Some now.m) ≡ Some most → P most i"), "(i : ℕ) → P now.m i")
        self.assertEqual(fill.decided("(most : ℤ) → (Some now.m) ≡ Some most → P most"), "P now.m")
        self.assertIsNone(fill.decided("false ≡ true → P"))

    def test_the_index_may_be_bound_before_another_name(self):
        said = fill.restricted("(i : ℕ) (x : ℤ) → get_elem? v i ≡ Some x → P x", "now.k")
        self.assertEqual(said, "(i : ℕ) (x : ℤ) → i < now.k → get_elem? v i ≡ Some x → P x")

    def test_what_is_left_of_a_spec_takes_the_variables_of_the_loop(self):
        f, loop = one(COUNT)
        said = fill.candidates(f, loop, fill.spec_bodies(SPECS))
        self.assertIn("now.count + specs.words_starting now.in_word now.byte-iterator ≡ specs.word_count now.args.text.now", said)
        self.assertFalse([c for c in said if "now.in_word +" in c], "a Bool isn't added up")

    def test_the_record_says_what_is_left_of_the_list(self):
        f, loop = one(LARGEST)
        text = fill.record("largest", "", ["from native.List use get_elem?"], {"largest": [(loop, fill.base(loop))]})
        self.assertIn("loop-n = λ now. (drop (length now.args.numbers.now - length now.n-iterator) now.args.numbers.now ≡ "
                      "now.n-iterator) × (length now.n-iterator ≤ length now.args.numbers.now);", text)
        self.assertEqual(text.count("get_elem?"), 1, "what the .rt file brings isn't imported again")

    def test_a_while_over_a_list_gets_its_bound_and_measure(self):
        f, loop = one("pub fn f(xs: &[u32]) { let mut i = 0; while i < xs.len() { i += 1; } }")
        self.assertEqual(fill.base(loop), ["now.i ≤ length now.args.xs.now"])
        self.assertEqual(loop.measure, "(length now.args.xs - now.i)")

    def test_a_range_over_a_list_is_a_walk_over_it(self):
        f, loop = one("pub fn f(xs: &[u32]) { for i in 0..xs.len() { } }")
        self.assertEqual(loop.left, "(drop now.i now.args.xs.now)")

    def test_proofs_that_somebody_wrote_are_left_alone(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "proofs").mkdir()
            (Path(d) / "proofs/Lib.antt").write_text(fill.DEFAULT + "\nmine = refl\n", encoding="utf-8")
            files, why = fill.fill(d, "no-such-cargo-rattle")
            self.assertIsNone(files)
            self.assertIn("nothing of yours is changed", why)


if __name__ == "__main__":
    unittest.main()
