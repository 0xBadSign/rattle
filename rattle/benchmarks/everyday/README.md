# Everyday functions

How much everyday code does Rattle prove when nobody writes a proof? The first 20 of the 100 functions planned in [#458](https://github.com/rattle-foundation/rattle/issues/458) give an initial answer. On Linux x86-64, preview 3 (`5e4eded2ac55`) proved 9 of 20 with the default tactic alone.

```console
$ python3 rattle/benchmarks/everyday/run.py --compiler ~/rattle-x86_64-linux --goals --threads 4
...
everyday functions: 20
    9  proved by the default tactic alone
    -  proved with a language model's help: not measured
   11  not proved by the default tactic
        10  a loop with no invariant
         1  `while` loops with no measure, so the tactic is not even tried
wrong versions: 20
    8  refused at a clause, with values that the tactic suggests
    1  refused at a clause, without values
   11  not proved, like the right version
    0  NOT PROVED, BUT NO CLAUSE IS REFUSED
    0  PROVED
```

"Alone" means that `proofs/` holds the one line that `cargo rattle new` writes, which turns on the default tactic, and no invariant, lemma or answer. Each function is proved as a library of its own. Some checks run only on a whole program ([what a yes says](../../../stack/cargo-rattle/README.md#prove-a-package)).

Seconds are elapsed time per pair, rounded by `run.py`. This includes building and running both examples and trying both proofs. These times come from one run with four prover threads.

| Function | What it is for | Seconds | Right version | Wrong version | Mistake |
|---|---|---:|---|---|---|
| [`checked_sum`](functions/checked_sum/lib.rt) | Totals prices in cents and reports overflow | 40 | no invariant | both unproved | Caps the sum at the largest `u32` |
| [`clamp`](functions/clamp/lib.rt) | Keeps a value between two limits | 28 | proved | with values | Compares with the lower limit twice |
| [`common_prefix`](functions/common_prefix/lib.rt) | Counts matching bytes at the start of two files | 37 | no invariant | both unproved | Includes the first byte that differs |
| [`count_words`](functions/count_words/lib.rt) | Counts the words of a text | 27 | no invariant | both unproved | Counts the spaces and adds 1 |
| [`day_of_year`](functions/day_of_year/lib.rt) | Finds the number of a day in its year | 27 | proved | with values | Forgets the leap day in every 400th year |
| [`first_index`](functions/first_index/lib.rt) | Finds the first row with a given ID | 22 | no invariant | both unproved | Keeps the last match |
| [`has_digit`](functions/has_digit/lib.rt) | Checks a password for an ASCII digit | 28 | no invariant | both unproved | Misses the digit 9 |
| [`hex_digit`](functions/hex_digit/lib.rt) | Reads one digit of a hexadecimal color code | 27 | proved | without values | Gives `a` the value 0 |
| [`is_sorted`](functions/is_sorted/lib.rt) | Checks that timestamps never go backwards | 29 | no invariant | both unproved | Rejects equal timestamps |
| [`largest`](functions/largest/lib.rt) | Finds the largest number of a list | 25 | no invariant | both unproved | Starts at 0 even if all numbers are negative |
| [`merge`](functions/merge/lib.rt) | Makes one sorted list out of two | 23 | no measure | both unproved | Forgets the end of the right list |
| [`next_track`](functions/next_track/lib.rt) | Advances through a playlist on repeat | 22 | proved | with values | Skips index 0 on wraparound |
| [`overlap_minutes`](functions/overlap_minutes/lib.rt) | Counts minutes shared by two bookings | 24 | proved | with values | Uses the later end |
| [`page_count`](functions/page_count/lib.rt) | Finds the fewest pages that fit all items | 22 | proved | with values | Drops a partly filled last page |
| [`parse_number`](functions/parse_number/lib.rt) | Reads a number from a text field | 23 | no invariant | both unproved | Takes an empty field for 0 |
| [`reverse_text`](functions/reverse_text/lib.rt) | Turns a text round, character by character | 26 | no invariant | both unproved | Turns the bytes round |
| [`round_dollars`](functions/round_dollars/lib.rt) | Rounds cents to the nearest dollar, ties up | 23 | proved | with values | Rounds 50 cents down |
| [`strip_spaces`](functions/strip_spaces/lib.rt) | Removes ASCII spaces from a pasted code | 22 | no invariant | both unproved | Also removes hyphens |
| [`to_clock`](functions/to_clock/lib.rt) | Turns seconds into hours, minutes and seconds | 21 | proved | with values | Counts whole hours again in the minutes |
| [`transfer`](functions/transfer/lib.rt) | Moves an amount from one account to another | 24 | proved | with values | Debits the payer before checking for room |

**How to read the results.** "With values" and "without values" mean that the right version proved and the tactic refused a clause of the wrong one. The values [are hints](../../../stack/cargo-rattle/PROVE-JSON.md#broken_by). Running both versions on the nine distinct inputs suggested for eight functions gave different answers in every case. For example, `page_count(1, 2)` needs one page and the wrong version gives zero. For `hex_digit` the tactic gave no values, but the call in [examples.json](examples.json) shows the mistake. The lowercase digit `f` gives 5 instead of 15.

"Both unproved" gives no evidence that the tactic spotted the mistake. In `merge` it never even tried a goal. Every pair still has an example where the answers differ. The runner checks both answers against [the recorded examples](examples.json) before counting the pair.

The first ten scored 4 of 10 on preview 2 (`af85f4ed9041`). The same four proved on preview 3. Of the ten added here, the five without loops proved and the five with loops did not. The mix of functions affects the score.

## Why the other functions are not proved

| Function | Goals that stay open | What is missing |
|---|---|---|
| `checked_sum` | `fits` and `overflow` | How the running total and a failed addition relate to the sum of the whole list |
| `common_prefix` | `same` | That all the bytes before the current pair matched |
| `count_words` | the clause and the addition to `count` | How many words started in the part already read, and why the count fits |
| `first_index` | `first` and `miss` | That no earlier row held the ID |
| `has_digit` | both clauses | That no byte so far was a digit, and that the byte in hand is one of the password's |
| `is_sorted` | `ordered` | How the adjacent comparisons establish the order of every earlier pair |
| `largest` | `in_list` and `no_larger` | That `most` is in the list, and that no number so far is larger |
| `merge` | all 19 goals | A measure for each of three `while` loops. The tactic tries no goal until it has those measures |
| `parse_number` | all three clauses | What the digits so far spell |
| `reverse_text` | the clause | What the text so far is the reverse of |
| `strip_spaces` | the clause | That the text built so far contains exactly the bytes already read except ASCII spaces |

In nine of the ten functions with `for` loops, only contract clauses stay open. For example, `first_index` proves that the row it finds has the right ID, but the search needs to remember that no earlier row matched. Automatic loop bounds ([#443](https://github.com/rattle-foundation/rattle/issues/443)) could help with `count_words` and `merge`. Bounds alone would leave the other clauses open.

## The rules

`functions/NAME/` holds `lib.rt`, the function with its contract, the contract in words and one line on what it is for; `wrong.rt`, the same contract with a mistake in the body that a tired person could make; and `specs.antt` where the contract needs a word that Rattle doesn't have. There is no place for a proof. `run.py --keep DIR` leaves the packages that it makes in a folder, to try one by hand.

A contract is written before the prover runs on its function. After that it changes only if it says the wrong thing, never because it isn't proved, and each change is listed here with its reason:

- No contract and no body has changed. After the first run, comments in five folders were made more exact: that only ASCII spaces part words (`count_words`), that only ASCII digits count (`has_digit`, `parse_number`), which years `day_of_year` takes, and that turning bytes round is right for all ASCII and not only for English letters (`reverse_text`).

To add a function, commit its two bodies, its contract in words and its example before you run `run.py`. Ask of the contract: which wrong answer would it allow? `run.py --only NAME --goals` then says what stays open.

How `run.py` counts:

- A goal on which the tactic stops at a limit of its own, or that it never tries, is not proved. It is no refusal either: a wrong version beside a proved one needs a clause of its contract that the tactic tried and refused.
- `run.py` ends with 1 if a wrong version is proved, or if it is not proved and no clause of its contract is refused while the right version is proved. Either can mean that the contract is too weak.
- It ends with 2, and no numbers, if anything broke on the way: a contract that doesn't compile, a proof run that crashed, contradicts itself or says something that `run.py` doesn't know.

CI tests this command on every pull request against a stand-in for the compiler (`test_run.py`). The measurements above come from a manual run with the real package on one machine.

## Checking a spec against a second one

The first spec of `count_words` walks through the text with the same flag as the body, so a mistake in the idea of a word would be in both. [`spec-checks/src/CountWords.antt`](spec-checks/src/CountWords.antt) has a second spec without a flag: it splits the text at the four bytes that separate words and counts the pieces that aren't empty. `specs_agree` proves that both give the same number for every list of bytes. Which bytes separate words is the same choice in both.

This is a project of its own, so that `run.py` never puts the lemma into the package that it measures. `CountWords/First.antt` is a copy of [the first spec](functions/count_words/specs.antt), and CI compares the two files. CI also checks the proof (`antt-proofs`), and that it assumes nothing. By hand, with an unpacked Linux package:

```console
$ ~/rattle-x86_64-linux/antt check --no-cache rattle/benchmarks/everyday/spec-checks/src
```
