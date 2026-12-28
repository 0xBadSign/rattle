# Checking bit equations by reflection

[The checker](../../lib/src/Lrat.antt) takes a clause database and a decoded
LRAT proof. It supports ordered reverse unit propagation (RUP) and deletion.
A solver may be untrusted. AnTT checks this implication for every input.

```antt
sound : (db : Formula) (p : Proof) → verify db p ≡ true → (v : Valuation) → Sat v db → ⊥
```

A literal is a binary variable number paired with its required Boolean value.
To justify an addition, put the proposed clause on a trail of literals assumed
false. Each hint names a database clause. Remove the literals on the trail.
A single remaining literal must be unassigned. Put its opposite on the trail.
The last hint must leave nothing. The proof shows that a model of the database
cannot deny the whole trail at that point. Thus it must satisfy the addition.
Deletion only weakens the database. `finish` checks the addition of the empty
clause and `stop` fails.

This is a proof language for the positive hints of LRAT. There is no file
parser, RAT pivot check or test for increasing line numbers. Supply distinct
identifiers and clauses without duplicate literals. Lookup chooses the newest
matching identifier, deletion drops all matches, and repeated literals count
separately. Soundness holds even without those input conventions.
[Examples](../../lib/src/Lrat/Examples.antt) include a chain of ten clauses,
learning and deletion, and failures proved by reduction.

## Two ways to use the checker

[BitEq](../../lib/native/src/BitEq.antt) reads equations on at most two
distinct input words joined by AND, OR and XOR. The call
`by_bits (reify atom) refl` reduces the goal to equality at an arbitrary digit.
For each of the four input rows where both sides agree,
[Decide](../../lib/src/Lrat/Decide.antt) emits a clause excluding that row.
A fixed three-step proof refutes the resulting counterexample formula.
Any disagreement would give a model, as proved in AnTT. This works at every
digit without enumerating a word. The [ChaCha20 proof](../../../stack/crypto/chacha20/specs/Lib.antt)
uses it for XOR cancellation in `xor_xor`. The bridge uses the existing
native natural numbers. The checker and the Boolean proof need no extension.

[The benchmark](benchmark.py) instead expands an entire word to measure larger
certificates. Each bit has three four-clause XOR gates computing `x ^ y`,
`y ^ x` and their difference. A final disjunction demands at least one
difference. For each bit, four RUP steps rule out a difference for the four
input pairs. Three more resolve away the inputs. The last step refutes the
disjunction. The generated theorem proves unsatisfiability of the supplied CNF.
The Python encoding is tested separately and plays no part in the tactic.

## Reproduce

From this directory, with a release build of AnTT, run

```sh
python3 -B -m unittest -v
python3 -B benchmark.py --antt ../../target/release/antt --control
```

Each case uses a fresh temporary project. Wall time covers one
`antt check --no-cache` including imports. The last two columns cost only
the declaration `refutation` in a separate `antt report --no-cache` run.
The script checks the verdict, clean trust and kernel admission. Times vary.
One Linux x86-64 run used Preview 3 (`0.1.0-preview.3+5e4eded2ac55`),
Python 3.13.5, four CPUs and 5 GiB. Steps count additions including the last.

| Case | Clauses | Steps | Hints | Check (s) | Kernel steps | Kernel (µs) |
|---|---:|---:|---:|---:|---:|---:|
| Chain | 10 | 1 | 10 | 1.873653 | 600 | 859 |
| 8 bits | 97 | 57 | 153 | 1.967747 | 18,701 | 4,731 |
| 16 bits | 193 | 113 | 305 | 2.019488 | 64,301 | 10,830 |
| 32 bits | 385 | 225 | 609 | 1.921729 | 237,350 | 53,352 |
| 64 bits | 769 | 449 | 1,217 | 2.569784 | 907,615 | 172,639 |
| 64, extra clauses last | 1,537 | 449 | 1,217 | 2.469663 | 907,615 | 151,727 |
| 64, extra clauses first | 1,537 | 449 | 1,217 | 2.781057 | 1,950,402 | 394,601 |

The 64-bit case fits the default limits. Doubling the width from 32 to 64
nearly quadrupled kernel steps. Database lookup scans a list from its head.
Summing the one-based positions of the hinted clauses after each insertion
gives 120,817 visits at 32 bits and 482,273 at 64 bits.
The two controls move the same 768 unused tautologies past the original
clauses, keeping the proof and identifiers fixed. Putting them first adds
590,592 visits (769 input hints times 768) and 1,042,787 kernel steps.
This identifies lookup as a major scaling cost. An indexed tree would be
worth testing before scaling to large traces. The result supports small
bitwise proofs. It gives no bound for carry chains, rotations or full ciphers.
