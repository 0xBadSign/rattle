# Chapter 1: A first program

In this chapter you will write your first plain-Rattle programs, attach simple `requires` and `ensures` contracts, and see why Rattle asks you to prove integer arithmetic and casts instead of checking them only at run time.

If you have not installed Rattle yet, follow [Install Rattle](../FIRST-PROOF.md#1-install-rattle) first. On Windows, Rattle compiles and runs programs but does not prove them yet; see [On Windows](../FIRST-PROOF.md#on-windows).

## From Rust to plain Rattle

When you come from Rust, three differences show up immediately. For the full comparison, see [Coming from Rust](../GUIDE.md#coming-from-rust).

1. **Contracts live above the body.** Between a function's signature and its opening `{`, you can write `requires { ... }` (what callers must make true) and `ensures { ... }` (what the function promises when it returns). The text inside the braces is written in AnTT, Rattle's proof language; it describes mathematical values and never runs.
2. **Operators carry proof goals.** In plain Rattle (what `cargo rattle new` generates), `+`, `-`, `*`, `/`, `%`, `<<`, `>>`, indexing, and narrowing `as` casts do not emit hidden runtime panics in a proved build. Instead, each one creates a proof obligation: you must prove that it cannot overflow, divide by zero, go out of bounds, or lose bits. See [Operators need proofs](../GUIDE.md#operators-need-proofs) and [Integers and overflow](../language/integers.md).
3. **IO is marked explicitly.** A function marked `#[total]` never panics and always returns, so it cannot do arbitrary IO. A `main` function that calls `println!` must be marked `#[unconfined]`, which lets it print at the cost of having no contract of its own.

A package created by `cargo rattle new` puts one line in `proofs/Lib.antt` to turn on the default tactic, which tries to prove every goal automatically (see [Prove it](../FIRST-PROOF.md#3-prove-it)):

```antt
pub from Rattle.core.specs.Lemmas.Auto use auto as default_tactic
```

## Your first proved function

Here is [`code/ch01/greet_total.rt`](code/ch01/greet_total.rt):

```rattle
/// Returns `x + 1` without overflowing a `u8`.
#[total]
fn increment(x: u8) -> u8
    requires { x < 255 }
    ensures { result ≡ x + 1 }
{
    x + 1
}

#[unconfined]
fn main() {
    println!("{}", increment(41));
}
```

Read it from top to bottom:

- `#[total]` promises that `increment` neither panics nor runs forever.
- `requires { x < 255 }` is a promise that every caller must prove. Inside `increment`, the checker may assume it. In `main`, `41 < 255` is obvious, so the call is allowed.
- `ensures { result ≡ x + 1 }` is a promise about the return value, named `result`. Notice `≡` (equality in AnTT) instead of Rust's `==`.
- Inside `increment`, the body `x + 1` creates an overflow goal: `x + 1 < 2 ^ 8`. Because `x < 255` holds on entry, `x + 1 < 256`, so the default tactic closes both the overflow goal and the `ensures` goal.

Notice also what happens when you compare the two commands:

- `cargo rattle run` builds without checking proofs. It inserts runtime checks on operators (so an overflow still panics) and ignores `requires` clauses.
- `cargo rattle prove` verifies every contract and every operator goal for **all** inputs allowed by `requires`, not just the `41` passed by `main`, and builds an executable with those runtime checks removed.

See [Make a program and run it](../FIRST-PROOF.md#2-make-a-program-and-run-it) and [Prove it](../FIRST-PROOF.md#3-prove-it) for recorded transcripts of both commands and of what happens when `proofs/Lib.antt` or `#[unconfined]` is missing.

## Multiple `requires` clauses

Most functions bound more than one input. You can stack several `requires` clauses, one per line. Here is [`code/ch01/minutes.rt`](code/ch01/minutes.rt):

```rattle
/// The number of minutes elapsed since midnight.
#[total]
fn minutes_since_midnight(hours: u32, minutes: u32) -> u32
    requires { hours < 24 }
    requires { minutes < 60 }
    ensures { result ≡ hours * 60 + minutes }
{
    hours * 60 + minutes
}

#[unconfined]
fn main() {
    println!("{}", minutes_since_midnight(9, 30));
    println!("{}", minutes_since_midnight(23, 59));
}
```

Here the body has two arithmetic operations: `hours * 60` and `(hours * 60) + minutes`. Both stay well below `2 ^ 32` because `hours < 24` and `minutes < 60`, so `hours * 60 + minutes < 1440`. If you drop either `requires` clause, the proof fails because a `u32` parameter could otherwise be large enough to overflow.

Notice that spaces appear around operators inside `{ ... }` (`hours * 60 + minutes`). AnTT allows operator symbols inside identifier names, so always separate operators from names and numbers with spaces.

## When wrapping is what you want

Not every counter should forbid overflow. If wrap-around is the behavior you actually want, call Rust's explicit wrapping methods instead of `+`, `-`, or `*`. They carry no overflow proof goal. Here is [`code/ch01/wrap_counter.rt`](code/ch01/wrap_counter.rt):

```rattle
/// Advances a wrapping 8-bit counter by 1.
#[total]
fn advance(step: u8) -> u8 {
    step.wrapping_add(1)
}

#[unconfined]
fn main() {
    println!("{}", advance(254));
    println!("{}", advance(255));
}
```

`advance` has no `requires` because `wrapping_add` is defined for every `u8` (it returns `0` for `255`). See [Integers and overflow](../language/integers.md#values) for the other `wrapping_`, `checked_`, `saturating_`, and `overflowing_` methods.

## Exercises

Write each solution as a standalone `.rt` file with `#[total]` on the helper function and `#[unconfined] fn main()` calling it.

1. **Fee subtraction.** Write `subtract_fee(amount: u32, fee: u32) -> u32` that returns `amount - fee`. Add the `requires` clause needed to prove that the subtraction cannot underflow, and an `ensures` clause stating the exact result.
2. **Days and hours to seconds.** Write `seconds_in(days: u32, hours: u32) -> u32` that computes `(days * 24 + hours) * 3600`. Bound `days` to at most `100` and `hours` to less than `24`, and state the exact `ensures` clause.
3. **Narrowing cast.** In plain Rattle, `x as u8` asks you to prove that `x` fits in a `u8`. Write `narrow_byte(x: u32) -> u8` using `x as u8`, with the `requires` and `ensures` clauses that prove no bits are lost.

## Solutions

### 1. Fee subtraction

[`code/ch01/ex_subtract_fee.rt`](code/ch01/ex_subtract_fee.rt):

```rattle
/// Subtracts `fee` from `amount` without underflowing.
#[total]
fn subtract_fee(amount: u32, fee: u32) -> u32
    requires { fee ≤ amount }
    ensures { result ≡ amount - fee }
{
    amount - fee
}

#[unconfined]
fn main() {
    println!("{}", subtract_fee(1000, 250));
}
```

Unsigned integers are natural numbers (`ℕ`) in contracts, where mathematical subtraction stops at `0`. Without `requires { fee ≤ amount }`, the underflow goal for `amount - fee` cannot be proved because a `u32` cannot hold a negative result.

### 2. Days and hours to seconds

[`code/ch01/ex_seconds_in.rt`](code/ch01/ex_seconds_in.rt):

```rattle
/// The number of seconds in `days` whole days plus `hours` hours.
#[total]
fn seconds_in(days: u32, hours: u32) -> u32
    requires { days ≤ 100 }
    requires { hours < 24 }
    ensures { result ≡ (days * 24 + hours) * 3600 }
{
    (days * 24 + hours) * 3600
}

#[unconfined]
fn main() {
    println!("{}", seconds_in(2, 3));
}
```

At the upper bounds `days = 100` and `hours = 23`, `(days * 24 + hours) * 3600` is `8_722_800`, well below `2 ^ 32`. Each intermediate step (`days * 24`, adding `hours`, multiplying by `3600`) stays in range.

### 3. Narrowing cast

[`code/ch01/ex_narrow_byte.rt`](code/ch01/ex_narrow_byte.rt):

```rattle
/// Converts `x` to a `u8`, proving that no bits are lost.
#[total]
fn narrow_byte(x: u32) -> u8
    requires { x < 256 }
    ensures { result ≡ x }
{
    x as u8
}

#[unconfined]
fn main() {
    println!("{}", narrow_byte(200));
}
```

In a proved build, `x as u8` does not silently truncate high bits: it requires proving `x < 256`. Once that holds, the numeric value is preserved unchanged, so `result ≡ x` holds. (See [Casts](../language/integers.md#casts) for how unproved builds and `#![dialect(Rust)]` differ.)
