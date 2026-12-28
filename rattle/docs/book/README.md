# Proving Rattle from Rust

This book teaches you how to prove small Rattle programs correct.

## Who this book is for

You already know Rust: ownership, borrowing, structs, enums, slices, `Option`, `Vec`, and basic Cargo workflows. You have **never proved anything** before. You do not need to know Agda, Lean, Coq, or AnTT before starting; every piece of contract and proof syntax is introduced when a program needs it.

This book complements the existing documentation rather than repeating it:

- [Your first proof](../FIRST-PROOF.md) walks through installing Rattle, running `cargo rattle prove`, and reading real checker output.
- [A guide to Rattle](../GUIDE.md) gives an overview of the language, contracts, proofs, and what is missing.
- [Rattle reference](../REFERENCE.md) has the detailed rules and edge cases.
- [Ten small proofs](../../examples/learn/README.md) offers ten bite-sized packages to copy and prove right after Chapter 3.

## Chapters

Chapters 1–3 are written in full. Chapters 4–7 are planned; the last column notes where existing documentation covers those topics in the meantime.

| # | Chapter | What it lets you do | Status |
|---|---|---|---|
| 1 | [A first program](01-first-program.md) | Turn a small Rust-like function into a proved plain-Rattle program with `requires`, `ensures`, `#[total]`, and `#[unconfined]`. | Written |
| 2 | [Contracts](02-contracts.md) | Specify behavior instead of echoing the body, using named clauses, `bool`, `i32`, `&`, `&mut`, slices, and `Option`, and spot contracts that are too weak. | Written |
| 3 | [Loops and invariants](03-loops-and-invariants.md) | Prove `while`, `for`, and `loop` code by writing invariants, termination measures, and small recursive specs in `specs/Lib.antt`. | Written |
| 4 | Reading a refused proof | Diagnose open goals, counterexamples, missing `requires`, weak invariants, and missing library lemmas without weakening your contract. | Planned ([when a proof does not go through](../FIRST-PROOF.md#when-a-proof-does-not-go-through), [the `rattle` skill](../../../skills/rattle/SKILL.md)) |
| 5 | Borrows and ownership in contracts | Reason about struct invariants (`ghost` fields), `Model` impls, `Vec` mutations, linear types, and trait ghost members. | Planned ([invariants and models](../REFERENCE.md#invariants-and-models), [linear types](../GUIDE.md#types-are-linear-unless-they-implement-drop)) |
| 6 | A proof by hand | Discharge goals that the default tactic cannot close, using AnTT lemmas, case splits, and separation-logic scripts for raw pointers. | Planned ([a proof by hand](../BY_HAND.md), [the `rattle` skill](../../../skills/rattle/SKILL.md#answering-goals)) |
| 7 | A small project | Organize a multi-file crate with `specs/`, `proofs/`, and `tests`, verify it end to end, and audit its contracts for strength. | Planned ([setting up a crate](../GUIDE.md#setting-up-a-crate), [ten small proofs](../../examples/learn/README.md)) |

## How to run the examples

Every `.rt` program shown in Chapters 1–3 is also saved as a standalone file under [`code/chNN/`](code) with its own `main`, byte-for-byte identical to the listing in the text.

To try one with `cargo rattle` (see [installation](../FIRST-PROOF.md#1-install-rattle); on Windows, Rattle compiles and runs programs but does not prove yet — see [On Windows](../FIRST-PROOF.md#on-windows)):

1. Create a package with `cargo rattle new NAME` (or copy the `Rattle.json` layout described in [Ten small proofs](../../examples/learn/01-invoice/Rattle.json)).
2. Replace `src/main.rt` with the chosen `.rt` file from `code/chNN/`.
3. Keep `proofs/Lib.antt` with the default tactic line shown in the chapter (or add `elements` where Chapter 2 and Chapter 3 ask for it).
4. For Chapter 3 programs, create `proofs/Invariants.antt` (and `specs/Lib.antt` when the contract names `specs.*`), replacing the crate name in `Rattle.CRATE.crate.given` and `Rattle.CRATE.specs` with the name in your `Rattle.json`.
5. Run `cargo rattle run` to execute the program with runtime checks, or `cargo rattle prove` to verify the contracts.

If you use Bazel instead of `cargo rattle`, see [setting up a crate](../GUIDE.md#setting-up-a-crate) and [a crate](../REFERENCE.md#a-crate).
