# Chapter 2: Contracts

In Chapter 1, each `ensures` clause repeated the function's body almost word for word. That checks safety, but it teaches you little about what the function is supposed to mean. In this chapter you will write contracts that describe behavior by cases, use `bool`, signed integers, references, slices, and `Option`, compose functions through their contracts alone, and watch out for contracts that are too weak.

For the full grammar and every kind of clause, see [Contracts in the guide](../GUIDE.md#contracts), [Contracts in the reference](../REFERENCE.md#contracts), [Each clause](../REFERENCE.md#each-clause), and [Functions and contracts](../language/functions.md).

## Mathematical values in clauses

Inside `{ ... }`, Rattle values are viewed as mathematical values from [the prelude](../../logic/generated/src/Prelude.antt) (summarized in [the `rattle` skill](../../../skills/rattle/SKILL.md#how-clauses-see-values)):

- Unsigned integers (`u8` to `u64`, `usize`) are `ℕ`, using `<`, `≤`, `>`, `≥`, `+`, `-`, `*`, `/`, `%`.
- Signed integers (`i32`, etc.) are `ℤ`, using `pos`, `+ℤ`, `-ℤ`, `*ℤ`, `<ℤ`, `>ℤ`, `≤ℤ`, `≥ℤ`.
- `bool` is `Bool`, with values `true` and `false`. `Bool` is data, not a proposition, so write `result ≡ true` or `result ≡ false`.
- Logic connectives are `≡` (equals), `≢` (not equals), `×` (and), `⊎` (or), `→` (implies), `¬` (not), `⊤` (true), and `⊥` (false).
- A shared reference `x: &T` is read as `x.now`. A mutable reference `x: &mut T` has `x.old` (on entry) and `x.new` (when the borrow ends).
- A slice `&[T]` or `Vec<T>` is a `List T`, with `length xs` for its length. Indexing in clauses uses `get_elem?`, imported with `ghost { from native.List use get_elem? };` (see [Imports](../REFERENCE.md#imports)).

## Named clauses and behavior by cases

Giving each `ensures` clause a name makes goals easier to read when a proof fails: a clause named `upper` becomes a goal named `returns-clause-upper`. It also encourages writing one clear property per line.

Here is [`code/ch02/clamp.rt`](code/ch02/clamp.rt):

```rattle
/// Restricts `value` to the inclusive range `low..=high`.
#[total]
fn clamp(value: u32, low: u32, high: u32) -> u32
    requires { low ≤ high }
    ensures lower { low ≤ result }
    ensures upper { result ≤ high }
    ensures kept { (low ≤ value) × (value ≤ high) → result ≡ value }
    ensures clipped_low { value < low → result ≡ low }
    ensures clipped_high { high < value → result ≡ high }
{
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

#[unconfined]
fn main() {
    println!("{}", clamp(5, 10, 20));
    println!("{}", clamp(15, 10, 20));
    println!("{}", clamp(25, 10, 20));
}
```

Look at why all five clauses matter. If you wrote only `lower` and `upper`, the buggy body `low` would still pass `cargo rattle prove`! Adding `kept`, `clipped_low`, and `clipped_high` specifies the exact output for every input that satisfies `low ≤ high`.

## Booleans and signed integers

Signed integers use `ℤ` and its own operators so they never mix accidentally with `ℕ`. Zero is written `pos 0`, and a negative number such as `-5` is written `pos 0 -ℤ pos 5` (see [Contracts in the reference](../REFERENCE.md#contracts)). Because `bool` is not a proposition, clauses test `result ≡ true` and `result ≡ false`.

Here is [`code/ch02/signed_temp.rt`](code/ch02/signed_temp.rt):

```rattle
/// Whether a temperature in Celsius is at or below freezing.
#[total]
fn is_freezing(celsius: i32) -> bool
    ensures cold { celsius ≤ℤ pos 0 → result ≡ true }
    ensures warm { pos 0 <ℤ celsius → result ≡ false }
{
    celsius <= 0
}

#[unconfined]
fn main() {
    println!("{}", is_freezing(-3));
    println!("{}", is_freezing(12));
}
```

Each branch of `celsius <= 0` satisfies one of the two implications and makes the other vacuously true.

## References and calling through contracts

A caller never sees a callee's body. When `deposit_twice` calls `deposit`, the checker uses only `deposit`'s `requires` and `ensures`:

- At each call site, the caller must prove the callee's `requires`.
- After the call returns, the caller may assume the callee's `ensures`.

For references, `stored.now` names what a `&u32` points to, while `stored.old` and `stored.new` name the value of a `&mut u32` before and after the call. Here is [`code/ch02/account.rt`](code/ch02/account.rt):

```rattle
/// Reads the current balance.
#[total]
fn balance(stored: &u32) -> u32
    ensures { result ≡ stored.now }
{
    *stored
}

/// Adds `amount` to `stored`, staying within the account cap.
#[total]
fn deposit(stored: &mut u32, amount: u32)
    requires { stored.old + amount ≤ 1_000_000 }
    ensures { stored.new ≡ stored.old + amount }
{
    *stored += amount;
}

/// Adds two deposits in order, proved solely from `deposit`'s contract.
#[total]
fn deposit_twice(stored: &mut u32, first: u32, second: u32)
    requires { stored.old + first + second ≤ 1_000_000 }
    ensures { stored.new ≡ stored.old + first + second }
{
    deposit(stored, first);
    deposit(stored, second);
}

#[unconfined]
fn main() {
    let mut total = 100;
    deposit_twice(&mut total, 50, 25);
    println!("{}", balance(&total));
}
```

In `deposit_twice`, the first call proves `stored.old + first ≤ 1_000_000` and learns that the intermediate value equals `stored.old + first`. The second call uses that fact to prove `(stored.old + first) + second ≤ 1_000_000` and conclude that the final value equals `stored.old + first + second`. If you removed `deposit`'s `ensures` clause, `deposit_twice` would fail to prove even though `deposit`'s body has not changed.

## Slices, `Option`, and `get_elem?`

`get_elem?` is not in the default prelude, so a file that uses it puts `ghost { from native.List use get_elem? };` at the top. `get_elem? xs i` returns `Some v` when `i` is in bounds and `None` when it is not.

Here is [`code/ch02/safe_first.rt`](code/ch02/safe_first.rt):

```rattle
ghost { from native.List use get_elem? };

/// Returns the first reading, or `None` if the slice is empty.
#[total]
fn first_reading(readings: &[u32]) -> Option<u32>
    ensures { result ≡ get_elem? readings.now 0 }
{
    if readings.is_empty() {
        None
    } else {
        Some(readings[0])
    }
}

#[unconfined]
fn main() {
    let samples = [18, 21, 19];
    let empty: [u32; 0] = [];
    println!("{:?}", first_reading(&samples));
    println!("{:?}", first_reading(&empty));
}
```

To prove the `None` branch, the default tactic needs one extra library rule set, `elements`, which knows that a list has nothing at or past its length (see [`rattle/examples/learn/02-lookup/proofs/Lib.antt`](../../examples/learn/02-lookup/proofs/Lib.antt)). Replace `proofs/Lib.antt` with:

```antt
from Rattle.core.specs.Lemmas.Auto use auto
from native.List use elements

pub ruleset default_tactic = (auto, elements)
```

Notice that `readings[0]` creates an in-bounds goal, which the `else` branch of `if readings.is_empty()` proves (see [Arrays, slices and `Vec`](../language/slices-and-vectors.md#contracts)).

## Watch out for weak contracts

A passing proof shows only that your code satisfies its contract — never that the contract says enough. For a worked example where a buggy `midpoint` passes a weak contract, read [What a yes says](../FIRST-PROOF.md#what-a-yes-says).

Two habits help catch weak contracts early:

- **Break the body on purpose.** After a proof succeeds, try returning a wrong constant or dropping a branch. If the proof still passes, your contract left that case unconstrained.
- **Check strength for public functions.** On Linux (preview 4 or later), `cargo rattle strength` asks whether each `pub fn`'s contract allows only one outcome for each input; see [A contract that says something](../FIRST-PROOF.md#4-a-contract-that-says-something).

## Exercises

1. **Absolute difference.** Write `abs_diff(a: u32, b: u32) -> u32` with two named `ensures` clauses (`ge` and `lt`) covering `b ≤ a` and `a < b`. Prove that neither subtraction underflows.
2. **Checked withdrawal.** Write `withdraw(stored: &mut u32, amount: u32) -> bool` that subtracts `amount` and returns `true` when there is enough stored, or leaves `stored` unchanged and returns `false` otherwise. Write named `ensures` clauses for both the return value and `stored.new` in both cases.
3. **Last element with fallback.** Using `ghost { from native.List use get_elem? };` and the `elements` rule set in `proofs/Lib.antt`, write `last_or(items: &[u32], fallback: u32) -> u32` that returns the last element or `fallback` when `items` is empty. Promise both cases.

## Solutions

### 1. Absolute difference

[`code/ch02/ex_abs_diff.rt`](code/ch02/ex_abs_diff.rt):

```rattle
/// The non-negative distance between `a` and `b`.
#[total]
fn abs_diff(a: u32, b: u32) -> u32
    ensures ge { b ≤ a → result ≡ a - b }
    ensures lt { a < b → result ≡ b - a }
{
    if a >= b {
        a - b
    } else {
        b - a
    }
}

#[unconfined]
fn main() {
    println!("{}", abs_diff(12, 7));
    println!("{}", abs_diff(7, 12));
}
```

Each branch of `if a >= b` both prevents underflow in its subtraction and directly satisfies its matching clause.

### 2. Checked withdrawal

[`code/ch02/ex_withdraw.rt`](code/ch02/ex_withdraw.rt):

```rattle
/// Subtracts `amount` if enough is stored, otherwise leaves `stored` unchanged.
#[total]
fn withdraw(stored: &mut u32, amount: u32) -> bool
    ensures ok_flag { amount ≤ stored.old → result ≡ true }
    ensures ok_value { amount ≤ stored.old → stored.new ≡ stored.old - amount }
    ensures refused_flag { stored.old < amount → result ≡ false }
    ensures refused_value { stored.old < amount → stored.new ≡ stored.old }
{
    if *stored >= amount {
        *stored -= amount;
        true
    } else {
        false
    }
}

#[unconfined]
fn main() {
    let mut total = 100;
    let first = withdraw(&mut total, 40);
    println!("{} {}", first, total);
    let second = withdraw(&mut total, 80);
    println!("{} {}", second, total);
}
```

Notice `refused_value`: without it, a buggy implementation that returned `false` after zeroing out `stored` would still pass.

### 3. Last element with fallback

[`code/ch02/ex_last_or.rt`](code/ch02/ex_last_or.rt) (with `elements` in `proofs/Lib.antt`, as in `safe_first.rt`):

```rattle
ghost { from native.List use get_elem? };

/// Returns the last element of `items`, or `fallback` if it is empty.
#[total]
fn last_or(items: &[u32], fallback: u32) -> u32
    ensures empty { length items.now ≡ 0 → result ≡ fallback }
    ensures present { (v : ℕ) → 0 < length items.now → get_elem? items.now (length items.now - 1) ≡ Some v → result ≡ v }
{
    if items.is_empty() {
        fallback
    } else {
        items[items.len() - 1]
    }
}

#[unconfined]
fn main() {
    let samples = [3, 6, 9];
    let empty: [u32; 0] = [];
    println!("{}", last_or(&samples, 0));
    println!("{}", last_or(&empty, 0));
}
```

In the `else` branch, `0 < length items.now` ensures both that `items.len() - 1` does not underflow and that `items[items.len() - 1]` is strictly below `length items.now`.
