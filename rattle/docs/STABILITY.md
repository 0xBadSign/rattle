# What 0.1 keeps stable

> **This is a proposal. The maintainers have not agreed to it.** Until they do, it promises nothing. Each choice that nobody has made yet is marked **Open**. It is a first step of [issue 460](https://github.com/rattle-foundation/rattle/issues/460).

Here `0.1.x` is one release, such as `0.1.0`, and `0.1.y` is a later one, such as `0.1.1`. In short, as proposed:

| Part | In 0.1 |
|---|---|
| A mistake in the checker | Is mended at once. This comes before every other promise |
| Proofs | May fail after an update |
| The language and the library's contracts | **Open** |
| Packages | Follow the RFCs, which are proposals too |

## Mistakes in the checker

A way to get `Proved` for something false is mended at once, even if the fix breaks programs, proofs or contracts. This covers AnTT and everything else that a verdict [trusts](THREAT_MODEL.md#what-is-trusted), such as the front end and the library's contracts.

*Example:* a contract in the library says that a function never panics, but it can. `0.1.1` corrects the contract, and your proof that relied on it now fails. That is intended.

Report such a mistake [privately](../../SECURITY.md). This rule does not say that every mistake is known: the threat model lists [known holes](THREAT_MODEL.md#known-holes).

- **Open:** what "at once" means: a new release right away, or within a stated time?
- **Open:** how users are told, and whether older releases are marked as unsafe to use.

## The language

A normal build also checks proofs, so "my program still builds" can mean two things: the code is still accepted, or it is still proved. Proofs are the next section.

*Example:* you write `#[total] pub fn max(x: u8, y: u8) -> u8` with an `ensures` clause on `0.1.0`. Nobody has yet decided that `0.1.1` must accept it.

- **Open:** which code that `0.1.x` accepts must `0.1.y` accept? All of it, only the [Rust dialect](GUIDE.md#starting-without-proofs), or none for sure?
- **Open:** are contracts included? The reference says that [their syntax is still changing](REFERENCE.md#contracts).
- **Open:** may a program that still builds behave differently, for example after a front-end bug is mended?
- **Open:** is a removed feature first marked as deprecated for some releases?

You can stay on one release: a [`rattle-toolchain.toml`](../../stack/cargo-rattle/README.md) file pins the compiler of a folder.

## Proofs

**A proof that works on `0.1.x` may fail on `0.1.y`**, after a tactic, a lemma, the library or the way that the compiler states a goal changes. A failed proof does not show that your program or contract is wrong.

*Example:* a proof ends in `grind_qf`, a tactic that searches for a proof. In `0.1.1` it searches differently and no longer finds this one. You then write more of the proof by hand, or stay on `0.1.0`.

So the language section cannot promise that a proved program stays proved, unless this one changes.

- **Open:** are the names and statements of some lemmas, or some tactics, kept through 0.1?
- **Open:** must release notes list the changes that can break a proof?

## Contracts of the library

A function promises less if, for example, its `ensures` says less, its `requires` asks more, or it is no longer `#[total]`. Code that calls it may then stop proving.

*Example:* a function promises `ensures { result ≡ specs.larger x y }`. A later release says only `ensures { x ≤ result }`. A caller that needs `y ≤ result` can no longer prove it.

A contract that is false is mended, as [above](#mistakes-in-the-checker).

- **Open:** may a correct contract of the library promise less in `0.1.y`?
- **Open:** if not, which contracts does this cover, and what checks it? [The list of contracts](CONTRACTS-JSON.md) could be compared between releases.

Much of the library has [no functional contract yet](GUIDE.md#what-is-missing), so there is nothing to keep there.

## Packages

This part repeats [the RFC for packages](../../rfcs/0000-packages.md) and [the RFC for an index](../../rfcs/0000-package-index.md). Neither is accepted yet, and not all of it is built.

- A version has three numbers. While the first is `0`, versions with the same first two are taken to be compatible.
- `requires` gives the least version that will do. A program has one version of each package.
- `Rattle.json` names each package's version and SHA-256. A build reads it and never picks another version.
- In the index, a version never changes. It can be yanked: it is no longer chosen for you, but a program that already names it keeps it.

*Example:* `requires` asks for `http` `0.1.0`. `0.1.1` is taken to be compatible, and `0.2.0` is not. Your build stays on the version in `Rattle.json` until you change it.

"Compatible" is a rule for choosing versions. It does not say that the package still builds or proves. A manifest's `rattle` key names the commit that the author proved with: it is a hint, and decides nothing.

This project runs no index yet ([issue 28](https://github.com/rattle-foundation/rattle/issues/28)). `requires` is [not accepted by the build yet](../../stack/cargo-rattle/README.md). If an author removes an archive, a build that needs to fetch it fails.

- **Open:** may a package's compatible version promise less?
- **Open:** must `0.1.y` read every `Rattle.json` that `0.1.x` reads? And the other way round? Today an unknown key in a package is refused.
- **Open:** do releases of Rattle itself follow the same rule for numbers as packages?

## What `Proved` covers

`Proved` means that your contracts hold of the program's MIR (the compiler's intermediate code), and that no run of that MIR has undefined behavior. On Linux x86-64, a second theorem about the compiler carries this to the executable. [What "proved" means](WHAT-IS-PROVED.md) has the details.

The levels are those of [Platforms and proof levels](../../docs/platforms.md): **A3** is about the output bytes against models of the processor and kernel, **A2** states calls into the OS as assumptions, and **A1** stops at MIR.

| System | Today | Aim |
|---|---|---|
| Linux x86-64 | **A3**, for programs without foreign code | A3 |
| Windows x86-64 | Programs run. **Nothing about them is proved** ([details](windows.md)) | A2 |
| Windows ARM64 | Nothing is proved | A2 |
| macOS on Apple silicon | AnTT runs there. Nothing is proved about programs for macOS | A2 |
| Linux ARM64 and RISC-V | Nothing is proved about their machine code | A3 |
| WebAssembly with WASI, Android | Nothing is proved about their output | A2 |
| iOS libraries, Python wheels, SPIR-V, StableHLO | Nothing is proved about their output | A1 at best |
| GPUs through PTX | [The guarantees do not reach a GPU](THREAT_MODEL.md#with-gpu-kernels) | A1 at best |

An aim is not a promise, and has no date.

*Example:* `cargo rattle prove` prints `Proved` for a program on Linux. You may rely on that for its Linux executable, not for a Windows build of the same source.

Even on Linux x86-64:

- It rests on a [trusted base](THREAT_MODEL.md#what-is-trusted) (AnTT, the front end, the definitions, the models, the build tools and more) and on [assumptions about the machine](THREAT_MODEL.md#the-machine) that nothing checks.
- It says nothing about time, memory use or side channels. A program may still run out of stack or heap.
- It is only as strong as your contracts: `ensures true` is proved by anything.
- With [foreign code](THREAT_MODEL.md#with-foreign-code), each foreign contract is an axiom and the proof stops at MIR. `cargo rattle prove` refuses such programs.
- [Axioms](THREAT_MODEL.md#with-axioms-in-proofs) that a crate opts into are assumed, and printed.
- A library's contracts should be relied on only through a proved program.
- A build with `--unproved` or `proved = False` proves nothing.

- **Open:** what a later 0.1 release may do to this table, for example whether it may add an assumption about the machine or drop a processor or Linux version.

## Not covered here

**Open:** whether 0.1 keeps command names and options, Bazel rules, and the JSON that tools read.
