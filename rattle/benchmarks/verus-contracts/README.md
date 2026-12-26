# Verus standard library contracts vs Rattle

This folder answers [#448](https://github.com/rattle-foundation/rattle/issues/448): how many of Verus's `assume_specification` entries for `Option`, `Result`, slices, and `Vec` are missing or stronger than Rattle's library, how 20 concrete missing or stronger contracts behave under `cargo-rattle prove`, and whether a script or a person (or agent) is needed to carry the rest over.

Across the four Verus files (`option.rs`, `result.rs`, `slice.rs`, `vec.rs`), Rattle already covers **142 of 156 (91.0%)** entries, leaving **14** missing or Verus-stronger entries (3 of which are the same `A: Allocator + Copy` vs `A: Allocator + Clone` allocator-bound difference on `Vec`, and 2 of which are `MutValue` final-length omissions in `core/specs`'s `LendsAll`/`LendsFirst`). Because fewer than 20 Verus entries across these four files are missing or stronger, the 20 trials below do not pretend all 20 came from missing Verus entries: they test **9 of the 14 Verus gaps**, **2 direct Verus companions** (`Vec::index_mut` and `&mut Vec::into_iter`), and **9 Rattle-side missing or stronger contracts** surfaced by the audit.

All 20 contracts were tested offline with `cargo-rattle prove` from Rattle `0.1.0-preview.3+5e4eded2ac55` against Rattle commit `4f367c522` and Verus commit `ee52eaca819f` (MIT License, see [LICENSE-VERUS](LICENSE-VERUS)), with zero axioms and zero `unproved` annotations. Each contract is paired with a planted-bug mutation (`wrong/`) to verify that the contract rejects a broken body.

## Summary of the four Verus files

Each of the 156 `assume_specification` entries in Verus's `source/vstd/std_specs/{option,result,slice,vec}.rs` is classified consistently:

- `already_covered`: Rattle has a contract covering all Verus guarantees at equal or wider generic and allocator bounds (Rattle's linear-type `Drop` bounds and `final fn clone_from` design are noted in the tables).
- `missing`: Rattle defines the item without a contract (or with `#[partial]` and trivial default ghost members).
- `verus_stronger`: Rattle has a contract, but Verus states an additional postcondition/effect guarantee or covers wider type/allocator bounds (`A: Allocator` vs `Global`, `A: Allocator + Clone` vs `A: Allocator + Copy`, or heterogeneous `T != U`).

| Verus file | Total specs | Already covered | Missing | Verus stronger | Not in Rattle | Full table |
|---|---:|---:|---:|---:|---:|---|
| `vstd/std_specs/option.rs` | 25 | 24 | 0 | 1 | 0 | [tables/option.md](tables/option.md) |
| `vstd/std_specs/result.rs` | 30 | 30 | 0 | 0 | 0 | [tables/result.md](tables/result.md) |
| `vstd/std_specs/slice.rs` | 68 | 63 | 2 | 3 | 0 | [tables/slice.md](tables/slice.md) |
| `vstd/std_specs/vec.rs` | 33 | 25 | 0 | 8 | 0 | [tables/vec.md](tables/vec.md) |
| **Total** | **156** | **142** | **2** | **12** | **0** | |

Across the four files, **142 of 156 (91.0%)** are already covered in Rattle's `core`, `alloc`, and `std` libraries, often with stronger guarantees (totality under `#![total]`, explicit `Allows.antt` effect bounds, `Drop.dropped` postconditions, and unconditional lawful `PartialEq` / `Ord` without `obeys_*_spec()` guards).

The 14 Verus `assume_specification` gaps are:

- **2 missing (`slice.rs`)**: `<[T; N] as Index<usize>>::index` and `<[T; N] as IndexMut<usize>>::index_mut` (`rattle/library/core/src/array/traits.rt:108-122`), both currently `#[partial]` with no `index_gives` / `index_mut_gives`.
- **12 Verus-stronger (`option.rs`: 1, `slice.rs`: 3, `vec.rs`: 8)**:
  - `Option::as_mut_slice` (`rattle/library/core/src/option/slices.rt:18`): the `None` branch states `(result.old ≡ []) × (self.new ≡ None)` and omits `result.new ≡ []`, whereas Verus guarantees `final(res)@.len() == res@.len()`.
  - `<[T]>::iter_mut` (`rattle/library/core/src/slice/iter.rt:41`, `rattle/library/core/specs/Traits/Iterator.antt:166-167`): `LendsAll whole it = (it.rest ≡ whole) × IsCounted it` (`it.len ≡ length it.rest.old`) omits `length self.new ≡ length self.old`, whereas Verus guarantees `remaining(&iter).len() == old(slice)@.len() == final(slice)@.len()` (`slice.rs:575`).
  - `<[T]>::split_first_mut` (`rattle/library/core/src/slice/parts.rt:143`, `rattle/library/core/specs/Sequences/Slice.antt:96-97`): `LendsFirst whole first rest = (whole.old ≡ first.old ∷ rest.old) × (whole.new ≡ first.new ∷ rest.new)` omits `length rest.new ≡ length rest.old`, whereas Verus guarantees `b@.len() == final(b)@.len()` (`slice.rs:686`).
  - `Vec::<T, A>::new_in` (`rattle/library/alloc/src/vec.rt:143`): calls `with_capacity_in(0, alloc)` and is marked `heap_aborts` in `Allows.antt:113`, whereas Verus's formal spec (`vec.rs:112-117`) guarantees emptiness (`v@ == Seq::<T>::empty()`) and `no_unwind` (non-allocation is noted only in a prose comment at `vec.rs:112`).
  - `<Vec<T, A> as Index<usize>>::index` (`rattle/library/alloc/src/vec/bounds.rt:11`): `Global`-only (`Vec<T>`), `usize`-only, and omits `ghost index_gives` and `total_if { ⊤ }`.
  - `<Vec<T, A> as AsRef<[T]>>::as_ref` (`rattle/library/alloc/src/vec.rt:611`): `Global`-only (`AsSlice<T>` for `Vec<T>`).
  - `<&'a Vec<T, A> as IntoIterator>::into_iter` (`rattle/library/alloc/src/vec.rt:700`): `Global`-only (`&'a Vec<T>`).
  - `<[T] as PartialEq<[U]>>::eq` and `<Vec<T, A1> as PartialEq<Vec<U, A2>>>::eq`: Rattle's lawful `core::cmp::PartialEq` is intentionally single-type (`rattle/library/core/src/cmp.rt:6`); heterogeneous and cross-allocator comparisons live on `lang::rust::LoosePartialEq` without contracts.
  - `Vec::<T, A>::split_off` (`rattle/library/alloc/src/vec/editing.rt:155`), `<Vec<T, A> as Clone>::clone` (`rattle/library/alloc/src/vec.rt:525`), and `<Vec<T, A> as Clone>::clone_from` (`rattle/library/core/src/clone.rt:43` via `alloc/src/vec.rt:525`): postconditions match Verus, but Rattle requires `A: Allocator + Copy` where Verus requires `A: Allocator + Clone`. Relaxing that bound requires editing `alloc/src/vec/editing.rt` and `alloc/src/vec.rt` directly rather than a downstream contract trial.

The audit also flagged stale documentation in `rattle/library/core/README.md`: `Option::as_mut_slice` (`rattle/library/core/src/option/slices.rt:18`), `RefSlice::is_sorted_by`, and `RefSlice::is_sorted_by_key` (`rattle/library/core/src/slice/sortedness.rt:9-52`) already have contracts, even though `core/README.md` still lists them as having none.

## Twenty contracts tested in standalone packages

The 20 standalone packages under [`trials/`](trials/) cover:

- **9 of the 14 Verus gaps** (`t01`, `t02`, `t03`, `t08`, `t10`, `t11`, `t12`, `t14`, `t17`; the other 5 are the 3 `A: Allocator + Copy` bounds in `alloc/src/vec/editing.rt:155` (`split_off`) and `alloc/src/vec.rt:525` (`clone`/`clone_from`), and 2 `MutValue` final-length omissions in `core/specs`'s `LendsAll`/`LendsFirst`, analogous to `t17`).
- **2 direct Verus companions** (`t09` `Vec::index_mut` matching Verus's `vec_index_mut`, and `t13` `&mut Vec::into_iter`).
- **9 Rattle-side missing or stronger contracts** surfaced by the audit across `Option`, `Result`, `slice`, and `Vec` (`t04`, `t05`, `t06`, `t07`, `t15`, `t16`, `t18`, `t19`, `t20`).

Each trial is labeled in [`trials.json`](trials.json) and in the table below by its implementation fidelity relative to `rattle/library/`:

- **`standalone_wrapper` (16 of 20)**: copies the library function body directly into a standalone wrapper function or local trait mirror (renaming `self` / qualifying imports as required by Rust's orphan or inherent-impl rules in a downstream package, and in `t08`/`t09` calling `.deref()`/`.deref_mut()` explicitly where `Vec::index`/`index_mut` use deref coercion).
- **`modelled_standalone` (4 of 20: `t03`, `t05`, `t06`, `t14`)**: cannot copy the upstream body directly without editing or rebuilding `core`/`alloc` because the real library body calls private or uncontracted helpers (`LoosePartialEq::eq_in_bulk` in `t03`, crate-private `pub(crate) to_mut_array` in `t05` and `t06`, and uncontracted heterogeneous `LoosePartialEq<Vec<U, B>>` in `t14`). Each exact difference is documented in `trials.json` and below.

Summary of `cargo-rattle prove` results:

- **16 of 20 proved** (`0` axioms, `0` `unproved`), and **16 of 16 planted bugs were refused** at a contract clause (`0` runner/compiler errors).
  - **11 of 16** proved with the default tactic (`auto`) alone.
  - **5 of 16** required explicit list lemmas or loop invariants in `proofs/` (`t03`, `t04`, `t05`, `t07`, `t16`).
- **4 of 20 refused** honestly, each isolating a concrete upstream library contract or compiler-elaboration limitation (all 4 root causes experimentally confirmed).

| # | Module | Contract | Origin | Fidelity | Right verdict | Time | Proof effort / refusal reason | Planted-bug (`wrong/`) verdict |
|---:|---|---|---|---|---|---:|---|---|
| 1 | `slice` | [`<[T; N] as Index<usize>>::index`](trials/t01_array_index/right/src/lib.rt) | Verus slice.rs #37 (missing) | `standalone_wrapper` | **proved** | 19.12s | default tactic (`auto`) alone | refused (`returns`) |
| 2 | `slice` | [`<[T; N] as IndexMut<usize>>::index_mut`](trials/t02_array_index_mut/right/src/lib.rt) | Verus slice.rs #38 (missing) | `standalone_wrapper` | **proved** | 18.05s | default tactic (`auto`) alone | refused (`returns`) |
| 3 | `slice` | [`<[T] as PartialEq<[U]>>::eq (heterogeneous)`](trials/t03_slice_partial_eq_hetero/right/src/lib.rt) | Verus slice.rs #40 (verus_stronger) | `modelled_standalone` | **proved** | 10.39s | Invariants.antt (`RestDecides` + measure) + 2 `passing` calls; copies `are_equal` loop without uncontracted `eq_in_bulk` | refused (`returns`) |
| 4 | `slice` | [`MutSlice::fill_with`](trials/t04_slice_fill_with/right/src/lib.rt) | Audit slice.rs / core/README.md (missing) | `standalone_wrapper` | **proved** | 11.32s | Invariants.antt (`Makes` over `IterMut`) + 3 goal terms | refused (`returns`) |
| 5 | `slice` | [`MutSlice::as_mut_array (with .new write-back)`](trials/t05_slice_as_mut_array/right/src/lib.rt) | Audit slice.rs / core/README.md (stronger) | `modelled_standalone` | **proved** | 10.58s | Added `take-length`, `drop-length`, `append-nil` to `default_tactic`; calls public `slice::chunk_at_mut(slice, 0)` instead of crate-private `to_mut_array` | refused (`returns`) |
| 6 | `slice` | [`MutSlice::first_chunk_mut (with .new write-back)`](trials/t06_slice_first_chunk_mut/right/src/lib.rt) | Audit slice.rs / core/README.md (stronger) | `modelled_standalone` | **proved** | 10.06s | default tactic (`auto`) alone; calls public `slice::chunk_at_mut(slice, 0)` instead of `split_first_chunk_mut` (which omits `.new` write-back) | refused (`returns`) |
| 7 | `slice` | [`RefSlice::is_sorted_by (total, removing #[partial])`](trials/t07_slice_is_sorted_by/right/src/lib.rt) | Audit slice.rs / core/src/slice/sortedness.rt (stronger) | `standalone_wrapper` | **proved** | 11.80s | Invariants.antt (`Runs`) + `begins` / `turns` (termination automatic) | refused (`returns-then-is_in_order, loop-later-preserved`) |
| 8 | `Vec` | [`<Vec<T, A> as Index<usize>>::index`](trials/t08_vec_index/right/src/lib.rt) | Verus vec.rs #14 (verus_stronger) | `standalone_wrapper` | **refused** | 9.77s | Refused: `deref-ends` (`Vec::deref` omits `total_if { ⊤ }`) | refused (`deref-ends, returns`) |
| 9 | `Vec` | [`<Vec<T, A> as IndexMut<usize>>::index_mut`](trials/t09_vec_index_mut/right/src/lib.rt) | Verus vec.rs companion vec_index_mut (verus_stronger) | `standalone_wrapper` | **refused** | 8.61s | Refused: `deref-ends`, `deref_mut-ends` (`Vec::deref`/`deref_mut` omit `total_if { ⊤ }`) | refused (`deref-ends, deref_mut-ends, returns`) |
| 10 | `Vec` | [`Vec::<T, A>::new_in (no-panic, total_if { ⊤ })`](trials/t10_vec_new_in/right/src/lib.rt) | Verus vec.rs #4 (verus_stronger) | `standalone_wrapper` | **refused** | 8.31s | Refused: `with_capacity_in-ends`, `with_capacity_in-allowed` (`with_capacity_in` contract does not expose zero-capacity termination or `no_effects`) | refused (`with_capacity_in-v-ends, with_capacity_in-v-allowed, push-ends, push-allowed, returns`) |
| 11 | `Vec` | [`<Vec<T, A> as AsSlice<T>>::as_ref`](trials/t11_vec_as_ref/right/src/lib.rt) | Verus vec.rs #21 (verus_stronger) | `standalone_wrapper` | **proved** | 10.02s | default tactic (`auto`) alone (`self.as_slice()`) | refused (`returns`) |
| 12 | `Vec` | [`<&'a Vec<T, A> as IntoIterator>::into_iter`](trials/t12_vec_ref_into_iter/right/src/lib.rt) | Verus vec.rs #33 (verus_stronger) | `standalone_wrapper` | **proved** | 11.18s | default tactic (`auto`) alone | refused (`returns`) |
| 13 | `Vec` | [`<&'a mut Vec<T, A> as IntoIterator>::into_iter`](trials/t13_vec_mut_into_iter/right/src/lib.rt) | Verus vec.rs companion to #33 (verus_stronger) | `standalone_wrapper` | **proved** | 10.53s | default tactic (`auto`) alone | refused (`returns`) |
| 14 | `Vec` | [`<Vec<T, A1> as PartialEq<Vec<T, A2>>>::eq (cross-allocator)`](trials/t14_vec_eq_cross_alloc/right/src/lib.rt) | Verus vec.rs #30 (verus_stronger) | `modelled_standalone` | **proved** | 10.05s | default tactic (`auto`) alone; models cross-allocator same-type `T` via lawful slice `PartialEq` instead of uncontracted `LoosePartialEq<Vec<U, B>>` | refused (`returns`) |
| 15 | `Vec` | [`<Vec<T, A> as AsMutSlice<T>>::as_mut`](trials/t15_vec_as_mut_slice_trait/right/src/lib.rt) | Audit vec.rs / core/README.md (missing) | `standalone_wrapper` | **proved** | 12.61s | default tactic (`auto`) alone (`self.as_mut_slice()`) | refused (`returns`) |
| 16 | `Vec` | [`Vec::<[T; N]>::into_flattened`](trials/t16_vec_into_flattened/right/src/lib.rt) | Audit vec.rs / std/README.md (missing) | `standalone_wrapper` | **proved** | 13.80s | Invariants.antt (outer + inner loops) + 1 `All` split term | refused (`returns-clause-items, returns-clause-len`) |
| 17 | `Option` | [`Option::<T>::as_mut_slice (explicit None result.new ≡ [])`](trials/t17_option_as_mut_slice/right/src/lib.rt) | Verus option.rs #23 (verus_stronger) | `standalone_wrapper` | **proved** | 10.10s | default tactic (`auto`) alone | refused (`returns`) |
| 18 | `Option` | [`Option::<T>::ok_or (with E-Drop.dropped on Some)`](trials/t18_option_ok_or/right/src/lib.rt) | Audit option.rs (Rattle-side stronger) | `standalone_wrapper` | **proved** | 10.35s | default tactic (`auto`) alone | refused (`returns-clause-drops_unused`) |
| 19 | `Result` | [`Result::<T, E>::ok (with E-Drop.dropped on Err)`](trials/t19_result_ok/right/src/lib.rt) | Audit result.rs (Rattle-side stronger) | `standalone_wrapper` | **refused** | 8.08s | Refused: `returns-clause-drops_err` (wildcard `Err(_)` drop-flag elaboration omits payload equality) | refused (`returns-clause-drops_err`) |
| 20 | `Result` | [`Result::<T, E>::unwrap_or (with T-Drop.dropped and E-Drop.dropped)`](trials/t20_result_unwrap_or/right/src/lib.rt) | Audit result.rs (Rattle-side stronger) | `standalone_wrapper` | **proved** | 10.49s | default tactic (`auto`) alone | refused (`returns-clause-drops_default`) |

## Root causes of the four refusals

Every refusal was isolated and checked with a targeted diagnostic run:

1. **`t08_vec_index` (`<Vec<T, A> as Index<usize>>::index`) and `t09_vec_index_mut` (`<Vec<T, A> as IndexMut<usize>>::index_mut`)**:
   - **Refused goals**: `deref-ends` (and `deref_mut-ends` on `t09`).
   - **Root cause**: In `rattle/library/alloc/src/vec.rt`, `Vec::len` (line 417) carries `total_if { ⊤ }`, decoupling termination from `A: Allocator`. By contrast, `DerefSlice::deref` (line 445) and `DerefSliceMut::deref_mut` (line 455) only state `limited_to no_effects` and omit `total_if { ⊤ }`, so their generated `total_if` still inherits `A: Allocator`'s `bounds-end`.
   - **Confirmation**: Removing `total_if { ⊤ }` from `t08` and `t09` makes both prove automatically (`rc=0`), confirming `ghost index_gives = { HasAt }` and `ghost index_mut_gives` already hold for generic `Vec<T, A>`. Adding `total_if { ⊤ }` to `Vec::deref` and `Vec::deref_mut` in `alloc/src/vec.rt` unblocks unconditional totality for custom-allocator `Vec` indexing.

2. **`t10_vec_new_in` (`Vec::<T, A>::new_in`)**:
   - **Refused goals**: `with_capacity_in-ends` and `with_capacity_in-allowed`.
   - **Root cause**: `t10` tests emptiness (`result ≡ []`), `#[total]` termination (`total_if { ⊤ }`), and `no_effects`/no-panic (matching Verus's formal `ensures v@ == Seq::<T>::empty()` and `no_unwind` at `vec.rs:112-117`; non-allocation is only in a prose comment there). At runtime, `Vec::new_in` (`rattle/library/alloc/src/vec.rt:143`) delegates to `Vec::with_capacity_in(0, alloc)` (`alloc/src/vec.rt:149`), which calls `allocate_in(&alloc, 0)` (`rattle/library/alloc/src/vec/buffer.rt:35`), and `allocate_in` explicitly checks `if count == 0` and returns a dangling buffer without calling the allocator or aborting. The refusal is therefore a **contract limitation**, not a runtime behavioral difference: `Vec::with_capacity_in`'s contract and `alloc/specs/Allows.antt:113,115` (`heap_aborts`) do not expose zero-capacity termination or `no_effects`, matching the note in `rattle/library/alloc/README.md` that "`Vec::new_in` ... may still abort by contract." Constructing `Header { buffer: dangling_address, capacity: 0, len: 0 }` directly in `new_in` (as `Vec::new` does) or exposing the `capacity == 0` case in `with_capacity_in`'s contract removes this contract gap.

3. **`t19_result_ok` (`Result::<T, E>::ok` with `E-Drop.dropped`)**:
   - **Refused goal**: `returns-clause-drops_err`.
   - **Root cause**: Rattle's `Result::ok` (`rattle/library/core/src/result.rt:71`) writes `Err(_) => None` with a wildcard pattern, unlike its twin `Result::err` (`rattle/library/core/src/result.rt:83`) which binds `Ok(_value) => None`. With the wildcard, MIR drop elaboration emits a drop-flag branch (`if-res-field-0`) that drops a fresh existential `left-res.field-0` without an equation tying it to `in-Err.field-0`, so `E-Drop.dropped error` cannot be deduced.
   - **Confirmation**: Changing only `Err(_) => None` to `Err(_error) => None` makes `t19` prove automatically (`rc=0`), explaining why `Result::err` already binds `_value` while `Result::ok` omitted `E-Drop.dropped`.

## Can a script translate the rest, or does a person (or an agent) have to?

**Verdict: a purely syntactic script cannot do the translation; an AI agent (or human) working in a live loop with `cargo-rattle prove` can, and should.**

Four concrete findings from this study explain why a rule-based script breaks down:

1. **Most Verus specs in core containers are already in Rattle (142/156 = 91.0%)**: before translating anything, each item must be audited semantically against Rattle's split module tree (`core`, `alloc`, `std`, trait forms, derived `Clone`/`PartialEq`/`Ord`, and crate-level `#![total]` + `Allows.antt`). A naive script looking for matching method paths misses Rattle's unsized trait forms (`AsSlice`, `AsMutSlice`, `DerefSlice`, `DerefSliceMut`), `RefSlice` / `MutSlice` split, and `panics_only_if` vs hard `requires`.
2. **Logic and type-system mismatch is semantic, not lexical**:
   - Verus models `Vec`/`slice` via `Seq<T>` (`@`), prophetic `final(x)`, `obeys_eq_spec()` guards, and trusted `no_unwind`.
   - Rattle models them via AnTT `List T`, `MutValue` (`.old`/`.new`), unconditional lawful single-type `PartialEq`/`Ord`, linear types with `Drop.dropped`, and trait ghost members (`index_gives`, `into_iter_gives`, `as_ref_gives`, `has_elements`).
   - Where Rattle deliberately diverges by design (for example, single-type `core::cmp::PartialEq` vs `LoosePartialEq`, `final fn clone_from`, `A: Copy` on `Vec::clone`/`split_off`), a mechanical script produces uncompilable or unwanted contracts.
3. **Only ~55% of new contracts prove with the default tactic alone (11/20)**:
   - One-line delegations (`t01`, `t02`, `t06`, `t11`-`t15`, `t17`, `t18`, `t20`) proved automatically once given the right ghost trait signature and `core::slice` imports.
   - Loop-bearing methods (`t03`, `t04`, `t07`, `t16`) and list-normalization steps (`t05`) required human/agent-written `proofs/Invariants.antt` and `proofs/Lib.antt` lemmas (`RestDecides`, `Makes`, `Runs`, `All`, `take-length`/`drop-length`). No script can synthesize those invariants for arbitrary library bodies.
4. **Refusals often point to upstream library edits, not bad contracts (4/20)**:
   - On `t08`, `t09`, `t10`, and `t19`, proving the Verus-strength contract requires small changes in `rattle/library/` itself (`total_if { ⊤ }` on `Vec::deref`/`deref_mut`, exposing zero-capacity non-allocation or direct dangling `Header` in `Vec::new_in`, binding `Err(_error)` in `Result::ok`). Diagnosing those requires reading the prover's open goals and the library implementation together.

**Recommended workflow for the remaining 442 `assume_specification` declarations across the 30 remaining files** (34 Rust files total in Verus `source/vstd/std_specs/`, including `vecdeque.rs`, `hash.rs`, `btree.rs`, `num.rs`, `atomic.rs`, `alloc.rs`, etc.): use a lightweight script only to inventory Verus `assume_specification` names against Rattle's symbol index, then let an agent (or human) triage each genuine gap, translate the contract idiomatically into AnTT, prove it (with planted-bug refusal) against `cargo-rattle prove`, and open small per-module library PRs with Verus's MIT credit updated in `NOTICE` and `rattle/NOTICE` for any newly covered files.

## Reproducing the run

With an unpacked preview 3 Linux release (`rattle-x86_64-linux`):

```console
$ python3 rattle/benchmarks/verus-contracts/run.py --compiler ~/rattle-x86_64-linux
```

To verify the suite layout, audit table counts, runner hardening, and absence of `axioms` or `unproved`:

```console
$ python3 -m unittest discover -s rattle/benchmarks/verus-contracts -p 'test_*.py'
```

## License

The Rattle code, proofs, and scripts in this folder are licensed under Apache 2.0 (`LICENSE`). The Verus specifications compared and translated in `tables/` and `trials/` originate from Verus (`verus-lang/verus`, commit `ee52eaca819f`), licensed under the MIT License; see [LICENSE-VERUS](LICENSE-VERUS) and the Verus attribution in `NOTICE`.
