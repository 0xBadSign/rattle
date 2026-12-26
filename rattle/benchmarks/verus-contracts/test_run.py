#!/usr/bin/env python3
# Copyright 2026 The Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Check that the 20 Verus/Rattle contract trials, audit tables, and runner are intact and honest."""

import contextlib
import io
import json
import pathlib
import re
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import run as runner  # noqa: E402

EXPECTED_TABLES = {
    "option.md": {"total": 25, "already_covered": 24, "missing": 0, "verus_stronger": 1, "not_in_rattle": 0},
    "result.md": {"total": 30, "already_covered": 30, "missing": 0, "verus_stronger": 0, "not_in_rattle": 0},
    "slice.md": {"total": 68, "already_covered": 63, "missing": 2, "verus_stronger": 3, "not_in_rattle": 0},
    "vec.md": {"total": 33, "already_covered": 25, "missing": 0, "verus_stronger": 8, "not_in_rattle": 0},
}


class VerusContractsSuiteTest(unittest.TestCase):
    def test_twenty_trials_and_files_exist(self):
        meta = json.loads((HERE / "trials.json").read_text(encoding="utf-8"))
        self.assertEqual(len(meta), 20)
        modules = {m["module"] for m in meta}
        self.assertEqual(modules, {"Option", "Result", "slice", "Vec"})

        for m in meta:
            tid = m["id"]
            self.assertIn(m.get("fidelity"), {"standalone_wrapper", "modelled_standalone"}, f"bad fidelity in {tid}")
            self.assertTrue(m.get("fidelity_note"), f"missing fidelity_note in {tid}")
            for kind in ("right", "wrong"):
                pkg = HERE / "trials" / tid / kind
                self.assertTrue((pkg / "Rattle.json").is_file(), f"missing Rattle.json in {pkg}")
                self.assertTrue((pkg / "src" / "lib.rt").is_file(), f"missing src/lib.rt in {pkg}")
                self.assertTrue((pkg / "proofs" / "Lib.antt").is_file(), f"missing proofs/Lib.antt in {pkg}")
                self.assertFalse((pkg / "target").exists(), f"unexpected build artifact target/ in {pkg}")

                manifest = json.loads((pkg / "Rattle.json").read_text(encoding="utf-8"))
                self.assertNotIn("axioms", manifest)
                rt = (pkg / "src" / "lib.rt").read_text(encoding="utf-8")
                self.assertNotIn("unproved", rt)
                for antt in (pkg / "proofs").glob("*.antt"):
                    txt = antt.read_text(encoding="utf-8")
                    self.assertNotIn("axiom ", txt)

    def test_audit_tables_license_and_counts_match_readme(self):
        self.assertTrue((HERE / "LICENSE-VERUS").is_file())
        totals = {"total": 0, "already_covered": 0, "missing": 0, "verus_stronger": 0, "not_in_rattle": 0}
        row_re = re.compile(r"^\|\s*\d+\s*\|[^|]+\|\s*\d+\s*\|\s*`([^`]+)`\s*\|")
        for name, expected in EXPECTED_TABLES.items():
            path = HERE / "tables" / name
            self.assertTrue(path.is_file(), f"missing tables/{name}")
            text = path.read_text(encoding="utf-8")
            counts = {"already_covered": 0, "missing": 0, "verus_stronger": 0, "not_in_rattle": 0}
            row_total = 0
            for line in text.splitlines():
                match = row_re.match(line)
                if match:
                    row_total += 1
                    cls = match.group(1)
                    self.assertIn(cls, counts, f"unknown classification {cls!r} in {name}")
                    counts[cls] += 1
            self.assertEqual(row_total, expected["total"], f"row count mismatch in {name}")
            for key in ("already_covered", "missing", "verus_stronger", "not_in_rattle"):
                self.assertEqual(counts[key], expected[key], f"{key} mismatch in {name}")
                totals[key] += counts[key]
            totals["total"] += row_total
            self.assertIn(f"Total `assume_specification` entries: **{expected['total']}**", text)
            self.assertIn(f"Already covered in Rattle: **{expected['already_covered']}**", text)
            self.assertIn(f"Missing in Rattle: **{expected['missing']}**", text)
            self.assertIn(f"Verus stronger than Rattle: **{expected['verus_stronger']}**", text)
            self.assertIn(f"Not in Rattle: **{expected['not_in_rattle']}**", text)

        self.assertEqual(totals, {"total": 156, "already_covered": 142, "missing": 2, "verus_stronger": 12, "not_in_rattle": 0})
        readme = (HERE / "README.md").read_text(encoding="utf-8")
        self.assertIn("**142 of 156 (91.0%)**", readme)
        self.assertIn("| **Total** | **156** | **142** | **2** | **12** | **0** |", readme)

    def test_summarize_counts(self):
        sample = [
            {
                "right": {"status": "proved", "goals": [], "errors": []},
                "wrong": {"status": "refused", "goals": ["returns"], "errors": []},
            },
            {
                "right": {"status": "refused", "goals": ["deref-ends"], "errors": []},
                "wrong": {"status": "refused", "goals": ["deref-ends", "returns"], "errors": []},
            },
            {
                "right": {"status": "proved", "goals": [], "errors": []},
                "wrong": {"status": "proved", "goals": [], "errors": []},
            },
            {
                "right": {"status": "error", "goals": [], "errors": ["missing prove-finished JSON event"]},
                "wrong": {"status": "error", "goals": [], "errors": ["missing prove-finished JSON event"]},
            },
        ]
        s = runner.summarize(sample)
        self.assertEqual(
            s,
            {"total": 4, "proved": 2, "refused": 1, "errors": 1, "bugs_caught": 1, "wrong_proved": 1},
        )

    def test_bin_false_compiler_fails_and_catches_no_mutation(self):
        with tempfile.TemporaryDirectory(prefix="rattle-verus-test-") as tmp:
            out_path = pathlib.Path(tmp) / "out.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = runner.main(
                    [
                        "--compiler",
                        "/bin/false",
                        "--only",
                        "t01_array_index",
                        "--workers",
                        "1",
                        "--jobs",
                        "1",
                        "--out",
                        str(out_path),
                    ]
                )
            self.assertNotEqual(rc, 0, "/bin/false must fail, never return 0")
            data = json.loads(out_path.read_text(encoding="utf-8"))
            self.assertEqual(
                data["summary"],
                {"total": 1, "proved": 0, "refused": 0, "errors": 1, "bugs_caught": 0, "wrong_proved": 0},
            )
            row = data["trials"][0]
            self.assertEqual(row["right"]["status"], "error")
            self.assertEqual(row["wrong"]["status"], "error")

    def test_bin_true_compiler_cannot_fake_proof(self):
        with tempfile.TemporaryDirectory(prefix="rattle-verus-test-") as tmp:
            out_path = pathlib.Path(tmp) / "out.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = runner.main(
                    [
                        "--compiler",
                        "/bin/true",
                        "--only",
                        "t01_array_index",
                        "--workers",
                        "1",
                        "--jobs",
                        "1",
                        "--out",
                        str(out_path),
                    ]
                )
            self.assertNotEqual(rc, 0, "/bin/true must fail, never count as proved")
            data = json.loads(out_path.read_text(encoding="utf-8"))
            self.assertEqual(data["summary"]["proved"], 0)
            self.assertEqual(data["summary"]["errors"], 1)

    def test_classify_prove_result_accepts_valid_proved_and_refused(self):
        status, goals, errors = runner.classify_prove_result(
            0,
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0}],
        )
        self.assertEqual((status, goals, errors), ("proved", [], []))

        status, goals, errors = runner.classify_prove_result(
            101,
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                {"reason": "unfold-suggestion", "version": 1, "goal_id": 0, "name": "returns"},
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
            ],
        )
        self.assertEqual((status, goals, errors), ("refused", ["returns"], []))

    def test_classify_prove_result_rejects_missing_or_bad_counts_on_proved(self):
        cases = [
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "errors": 0}],
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0}],
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "goals": 0, "errors": 0}],
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": False, "errors": 0}],
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": -1, "errors": 0}],
            [{"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 1, "errors": 0}],
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "proved"},
                {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
            ],
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "proved"},
                {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 1, "errors": 0},
            ],
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
            ],
        ]
        for events in cases:
            status, _, errors = runner.classify_prove_result(0, events)
            self.assertEqual(status, "error", f"expected error for {events}")
            self.assertTrue(errors)

    def test_classify_prove_result_rejects_duplicate_or_non_final_prove_finished(self):
        cases = [
            (
                0,
                [
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                ],
            ),
            (
                101,
                [
                    {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                ],
            ),
            (
                0,
                [
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                    {"reason": "unfold-suggestion", "version": 1, "goal_id": 0},
                ],
            ),
        ]
        for rc, events in cases:
            status, _, errors = runner.classify_prove_result(rc, events)
            self.assertEqual(status, "error", f"expected error for {events}")
            self.assertTrue(errors)

    def test_classify_prove_result_rejects_error_events_and_malformed_errors(self):
        cases = [
            (
                0,
                [
                    {"reason": "error", "version": 1, "message": "compiler error"},
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                ],
            ),
            (
                0,
                [
                    {"reason": "error", "version": 1},
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                ],
            ),
            (
                0,
                [
                    {"reason": "error", "version": 1, "message": ""},
                    {"reason": "prove-finished", "version": 1, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 1},
                ],
            ),
            (
                101,
                [
                    {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                    {"reason": "error", "version": 1, "message": 123},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                ],
            ),
        ]
        for rc, events in cases:
            status, _, errors = runner.classify_prove_result(rc, events)
            self.assertEqual(status, "error", f"expected error for {events}")
            self.assertTrue(errors)

    def test_classify_prove_result_rejects_timed_out_or_open_goal_on_refused(self):
        for bad_status in ("timed_out", "open"):
            events = [
                {"reason": "goal", "version": 1, "name": "returns", "status": bad_status},
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
            ]
            status, _, errors = runner.classify_prove_result(101, events)
            self.assertEqual(status, "error", f"expected error for status {bad_status!r}")
            self.assertTrue(any(bad_status in e for e in errors))

    def test_classify_prove_result_rejects_inconsistent_goal_counts(self):
        cases = [
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 2, "errors": 0},
            ],
            [
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
            ],
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 0, "errors": 0},
            ],
            [
                {"reason": "goal", "version": 1, "name": "returns", "status": "refused"},
                {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 0, "goals": 1, "errors": 0},
            ],
        ]
        for events in cases:
            status, _, errors = runner.classify_prove_result(101, events)
            self.assertEqual(status, "error", f"expected error for {events}")
            self.assertTrue(errors)

    def test_classify_prove_result_rejects_malformed_goal_status_or_version(self):
        cases = [
            (
                101,
                [
                    {"reason": "goal", "version": 1, "name": "returns", "status": "unknown"},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                ],
            ),
            (
                101,
                [
                    {"reason": "goal", "version": 1, "name": "returns"},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                ],
            ),
            (
                101,
                [
                    {"reason": "goal", "version": 1, "name": "", "status": "refused"},
                    {"reason": "prove-finished", "version": 1, "verdict": "refused", "exit_status": 101, "goals": 1, "errors": 0},
                ],
            ),
            (
                0,
                [
                    {"reason": "prove-finished", "version": 2, "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                ],
            ),
            (
                0,
                [
                    {"reason": "prove-finished", "verdict": "proved", "exit_status": 0, "goals": 0, "errors": 0},
                ],
            ),
        ]
        for rc, events in cases:
            status, _, errors = runner.classify_prove_result(rc, events)
            self.assertEqual(status, "error", f"expected error for {events}")
            self.assertTrue(errors)


if __name__ == "__main__":
    unittest.main()
