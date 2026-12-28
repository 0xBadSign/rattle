# Chapter 3: Loops and invariants

The checker does not know how many times a loop will run. To prove anything about the state inside or after a loop, you supply a **loop invariant**: a statement that holds every time execution reaches the top of the loop. In a `#[total]` function, a `while` or `loop` also needs a **measure**: a natural number (`ℕ`) that strictly decreases on every pass, showing that the loop terminates.

In Rattle, invariants and measures live in `proofs/Invariants.antt`, not inside your `.rt` source file. For the reference rules and recorded error messages, see [A loop and its invariant](../FIRST-PROOF.md#5-a-loop-and-its-invariant), [A loop](../REFERENCE.md#a-loop), and [`while`, `loop` and `for`](../language/loops.md).

## What an invariant must do

Think of an invariant as a contract for one turn of the loop. The checker asks three questions about it:

1. **On entry:** is it true before the first iteration?
2. **Preserved:** if it is true at the top of an iteration and the loop continues, is it still true at the top of the next iteration?
3. **On exit:** when the loop stops, does the invariant together with the exit condition prove everything after the loop (including `ensures`)?

For termination in a `#[total]` function, the checker also asks one question about the measure:

4. **Decreases:** does the measure strictly shrink on every pass back to the top of the loop? (Because it is a `ℕ`, it cannot go below `0`.)

Remember that an AnTT file imports nothing by itself, not even `ℕ` or `≤`. The `proofs/Invariants.antt` files below import exactly what they use, and write `CRATE` where you put your crate's name from `Rattle.json`.

## A `while` loop without `specs/`

Start with a `while` loop that needs no custom specification. Here is [`code/ch03/count_up.rt`](code/ch03/count_up.rt):

```rattle
/// Counts from `0` up to `limit` and returns `limit`.
#[total]
fn count_up(limit: u32) -> u32
    ensures { result ≡ limit }
{
    let mut i = 0;
    while i < limit {
        i += 1;
    }
    i
}

#[unconfined]
fn main() {
    println!("{}", count_up(5));
}
```

The loop is named `loop-i` after its variable `i`. Its `proofs/Invariants.antt` (using crate name `count_up`) is:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.count_up.crate.given use count_up-given
from Prim.Native.Nat use ◌-◌, ◌≤◌

abbrev pub count_up {𝓁} : count_up-given {𝓁, _}
count_up = record {
  loop-i = λ now. now.i ≤ now.args.limit;
  loop-i-measure = λ now. now.args.limit - now.i;
}
```

Check all four questions by hand:

1. **On entry:** `0 ≤ limit` holds for every `u32`.
2. **Preserved:** when `i < limit`, `i + 1` fits in `u32` (since `limit < 2 ^ 32`) and `i + 1 ≤ limit`.
3. **On exit:** when `i < limit` is false and `i ≤ limit` holds, `i ≡ limit`.
4. **Decreases:** when `i < limit`, `limit - (i + 1) < limit - i`.

Notice that the invariant `now.i ≤ now.args.limit` is essential even for safety: without it, `i` could be anything inside the loop, so `i += 1` would have an open overflow goal.

## Searching a slice with early `return`

A `while` loop over a slice combines indexing with a quantified fact about every element seen so far. Here is [`code/ch03/find_zero.rt`](code/ch03/find_zero.rt):

```rattle
ghost { from native.List use get_elem? };

/// Returns the index of a `0` in `items`, or `None` if there is none.
#[total]
fn find_zero(items: &[u32]) -> Option<usize>
    ensures found { (i : ℕ) → result ≡ Some i → get_elem? items.now i ≡ Some 0 }
    ensures none { result ≡ None → (j : ℕ) → get_elem? items.now j ≢ Some 0 }
{
    let mut i = 0;
    while i < items.len() {
        if items[i] == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[unconfined]
fn main() {
    let with_zero = [4, 7, 0, 2];
    let without_zero = [4, 7, 2];
    println!("{:?}", find_zero(&with_zero));
    println!("{:?}", find_zero(&without_zero));
}
```

Its `proofs/Invariants.antt` states both the index bound and what the loop has already ruled out:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.find_zero.crate.given use find_zero-given
from Prim.Native.Nat use ℕ, ◌-◌, ◌<◌, ◌≤◌
from RattleGenerated.Prelude use Some, ◌≢◌
from native.List use get_elem?, length

abbrev pub find_zero {𝓁} : find_zero-given {𝓁, _}
find_zero = record {
  loop-i = λ now. (now.i ≤ length now.items.now) × ((j : ℕ) → j < now.i → get_elem? now.items.now j ≢ Some 0);
  loop-i-measure = λ now. length now.items - now.i;
}
```

Notice the difference between `now.items.now` in `loop-i` and `now.items` in `loop-i-measure`: invariants view a `&` parameter through `.now`, while measures see the underlying list directly (see [Invariants in the `rattle` skill](../../../skills/rattle/SKILL.md#invariants)).

Because the `none` clause talks about indices past the end of `items`, `proofs/Lib.antt` needs `elements` as in Chapter 2:

```antt
from Rattle.core.specs.Lemmas.Auto use auto
from native.List use elements

pub ruleset default_tactic = (auto, elements)
```

Notice one subtle point: the `found` clause guarantees that the returned index holds `0`, but does not promise it is the *first* `0`. To see the extra clause for "first", compare with [`rattle/examples/learn/03-newline`](../../examples/learn/03-newline/README.md).

## A `for` loop with a recursive spec

Loops over a slice with `for &x in items` are often simpler to prove than index loops. You define the expected answer recursively in `specs/Lib.antt`, and the loop invariant mentions `now.x-iterator` — the list of items the loop has not visited yet. A slice `for` loop needs no measure.

First, write `specs/Lib.antt`:

```antt
from Prim.Native.Nat use ℕ, ◌+◌
from native.Bool use eqb
from std.Bool use cond
from std.List use List, [], ◌∷◌

abbrev pub zeros : List ℕ → ℕ
zeros [] = 0
zeros (x ∷ rest) = cond (eqb x 0) 1 0 + zeros rest
```

`abbrev pub` lets the checker and tactics look inside the definition of `zeros`. Here is [`code/ch03/count_zeros.rt`](code/ch03/count_zeros.rt):

```rattle
/// Counts how many entries in `items` equal `0`.
#[total]
fn count_zeros(items: &[u32]) -> usize
    ensures { result ≡ specs.zeros items.now }
{
    let mut count = 0;
    for &x in items {
        if x == 0 {
            count += 1;
        }
    }
    count
}

#[unconfined]
fn main() {
    let samples = [0, 4, 0, 7, 0];
    println!("{}", count_zeros(&samples));
}
```

And its `proofs/Invariants.antt`:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.count_zeros.crate.given use count_zeros-given
from Rattle.count_zeros.specs use zeros
from Prim.Native.Nat use ℕ, ◌+◌, ◌≤◌
from native.List use length
from std.Path use ◌≡◌

abbrev pub count_zeros {𝓁} : count_zeros-given {𝓁, _}
count_zeros = record {
  loop-x = λ now. (now.count + zeros now.x-iterator ≡ zeros now.items.now) × (now.count + length now.x-iterator ≤ length now.items.now);
}
```

The invariant has two halves:

- `now.count + zeros now.x-iterator ≡ zeros now.items.now`: what has been counted so far, plus what remains in `now.x-iterator`, equals the total for the whole slice. When `now.x-iterator` becomes `[]`, `zeros []` is `0`, so `now.count ≡ zeros now.items.now`.
- `now.count + length now.x-iterator ≤ length now.items.now`: `count` can never exceed the slice's length, so `count += 1` cannot overflow `usize`.

## A `loop` with `break`

A bare `loop` checks its exit condition inside the body, so its invariant must hold *before* the `if ... { break; }` runs. Here is [`code/ch03/next_step_at_least.rt`](code/ch03/next_step_at_least.rt):

```rattle
/// Adds `step` repeatedly starting from `0` until reaching at least `target`.
#[total]
fn next_step_at_least(target: u32, step: u32) -> u32
    requires { 0 < step }
    requires { target ≤ 1_000_000 }
    requires { step ≤ 1_000_000 }
    ensures lower { target ≤ result }
    ensures upper { result < target + step }
{
    let mut current = 0;
    loop {
        if current >= target {
            break;
        }
        current += step;
    }
    current
}

#[unconfined]
fn main() {
    println!("{}", next_step_at_least(17, 5));
    println!("{}", next_step_at_least(0, 5));
}
```

And its `proofs/Invariants.antt`:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.next_step_at_least.crate.given use next_step_at_least-given
from Prim.Native.Nat use ◌+◌, ◌-◌, ◌<◌

abbrev pub next_step_at_least {𝓁} : next_step_at_least-given {𝓁, _}
next_step_at_least = record {
  loop-current = λ now. now.current < now.args.target + now.args.step;
  loop-current-measure = λ now. now.args.target + now.args.step - now.current;
}
```

If `current < target` holds when the body skips the `break`, then adding `step` gives `current + step < target + step`. Both `step` and `target` are bounded by `1_000_000`, so `current + step` cannot overflow `u32`, the invariant stays true, and the measure shrinks by `step > 0`.

## Naming loops and guessing invariants

- A `for` loop is named after its pattern variable (`loop-x` for `for &x in items`).
- A `while` or `loop` is named after the variable it updates (`loop-i`, `loop-current`).
- A labeled loop such as `'scan: while ...` uses its label (`scan` and `scan-measure`).

For more details, see [Invariants in the `rattle` skill](../../../skills/rattle/SKILL.md#invariants). For simple loops on Linux (preview 4 or later), `cargo rattle prove --fill` can also guess an invariant and write `proofs/Invariants.antt` for you; see [A loop and its invariant](../FIRST-PROOF.md#5-a-loop-and-its-invariant).

## Exercises

1. **Remainder by subtraction.** Write `remainder_by_loop(start: u32, step: u32) -> u32` with `requires { 0 < step }` and `ensures { result < step }`. Subtract `step` in a `while` loop while `value >= step`. Write its `proofs/Invariants.antt`. (Note: think about whether `result < step` alone rules out returning `0`!)
2. **First element above a limit.** Write `find_first_above(items: &[u32], limit: u32) -> Option<usize>` that returns the index of the first element strictly greater than `limit`, or `None`. State `found`, `first`, and `none`, and write its `proofs/Invariants.antt` (with `elements` in `proofs/Lib.antt`).
3. **Count even numbers.** Define `evens : List ℕ → ℕ` in `specs/Lib.antt` using `%`, write `count_even(items: &[u32]) -> usize` with a `for &x in items` loop and `ensures { result ≡ specs.evens items.now }`, and write its `proofs/Invariants.antt`.

## Solutions

### 1. Remainder by subtraction

[`code/ch03/ex_remainder_by_loop.rt`](code/ch03/ex_remainder_by_loop.rt):

```rattle
/// Subtracts `step` from `start` until the remaining value is below `step`.
#[total]
fn remainder_by_loop(start: u32, step: u32) -> u32
    requires { 0 < step }
    ensures { result < step }
{
    let mut value = start;
    while value >= step {
        value -= step;
    }
    value
}

#[unconfined]
fn main() {
    println!("{}", remainder_by_loop(17, 5));
    println!("{}", remainder_by_loop(3, 5));
}
```

`proofs/Invariants.antt`:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.remainder_by_loop.crate.given use remainder_by_loop-given
from Prim.Native.Nat use ◌≤◌

abbrev pub remainder_by_loop {𝓁} : remainder_by_loop-given {𝓁, _}
remainder_by_loop = record {
  loop-value = λ now. now.value ≤ now.args.start;
  loop-value-measure = λ now. now.value;
}
```

Because `step > 0` and the loop runs only while `value >= step`, `value -= step` never underflows and strictly lowers the measure `now.value`. When the loop exits, `value < step` holds. As the exercise notes, this contract only states the bound `result < step`, not `result ≡ start % step`.

### 2. First element above a limit

[`code/ch03/ex_find_first_above.rt`](code/ch03/ex_find_first_above.rt) (with `elements` in `proofs/Lib.antt`):

```rattle
ghost { from native.List use get_elem? };

/// Returns the index of the first element strictly above `limit`, or `None`.
#[total]
fn find_first_above(items: &[u32], limit: u32) -> Option<usize>
    ensures found { (i v : ℕ) → result ≡ Some i → get_elem? items.now i ≡ Some v → limit < v }
    ensures first { (i j v : ℕ) → result ≡ Some i → j < i → get_elem? items.now j ≡ Some v → v ≤ limit }
    ensures none { (j v : ℕ) → result ≡ None → get_elem? items.now j ≡ Some v → v ≤ limit }
{
    let mut i = 0;
    while i < items.len() {
        if items[i] > limit {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[unconfined]
fn main() {
    let samples = [2, 5, 9, 12];
    println!("{:?}", find_first_above(&samples, 5));
    println!("{:?}", find_first_above(&samples, 20));
}
```

`proofs/Invariants.antt`:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.find_first_above.crate.given use find_first_above-given
from Prim.Native.Nat use ℕ, ◌-◌, ◌<◌, ◌≤◌
from RattleGenerated.Prelude use Some, ◌≡◌
from native.List use get_elem?, length

abbrev pub find_first_above {𝓁} : find_first_above-given {𝓁, _}
find_first_above = record {
  loop-i = λ now. (now.i ≤ length now.items.now)
    × ((j v : ℕ) → j < now.i → get_elem? now.items.now j ≡ Some v → v ≤ now.limit);
  loop-i-measure = λ now. length now.items - now.i;
}
```

Because every index below `now.i` is already known to be `≤ limit`, returning `Some(i)` immediately satisfies both `found` and `first`, and finishing the loop satisfies `none`.

### 3. Count even numbers

`specs/Lib.antt`:

```antt
from Prim.Native.Nat use ℕ, ◌+◌, ◌%◌
from native.Bool use eqb
from std.Bool use cond
from std.List use List, [], ◌∷◌

abbrev pub evens : List ℕ → ℕ
evens [] = 0
evens (x ∷ rest) = cond (eqb (x % 2) 0) 1 0 + evens rest
```

[`code/ch03/ex_count_even.rt`](code/ch03/ex_count_even.rt):

```rattle
/// Counts how many entries in `items` are even.
#[total]
fn count_even(items: &[u32]) -> usize
    ensures { result ≡ specs.evens items.now }
{
    let mut count = 0;
    for &x in items {
        if x % 2 == 0 {
            count += 1;
        }
    }
    count
}

#[unconfined]
fn main() {
    let samples = [2, 5, 8, 9, 0];
    println!("{}", count_even(&samples));
}
```

`proofs/Invariants.antt`:

```antt
from RattleGenerated.Prelude use ThisTarget
mod invariants ⦃this_target : ThisTarget⦄ where

from Rattle.count_even.crate.given use count_even-given
from Rattle.count_even.specs use evens
from Prim.Native.Nat use ℕ, ◌+◌, ◌≤◌
from native.List use length
from std.Path use ◌≡◌

abbrev pub count_even {𝓁} : count_even-given {𝓁, _}
count_even = record {
  loop-x = λ now. (now.count + evens now.x-iterator ≡ evens now.items.now) × (now.count + length now.x-iterator ≤ length now.items.now);
}
```

## Where to go next

You now have the tools to write and prove small functions with contracts and loops. For ten more worked packages that introduce structs, enums, binary search, permutations, and custom AnTT lemmas one step at a time, continue with [Ten small proofs](../../examples/learn/README.md).
