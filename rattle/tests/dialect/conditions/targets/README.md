# What a target's values are

`targets.sh` compares `cfg` and `std::env::consts` with Rust's, for each target that `rattle --print target-list` names. It also builds `std` without a target's file of constants, which has to be refused.

`rustc/NAME.txt` is the output of `rustc --print cfg --target TRIPLE`, unedited, from rustc 1.99.0-nightly (d453bdd8f 2026-08-14), the nightly-2026-08-15 that `antt/rust-toolchain.toml` pins:

| Target | TRIPLE |
|---|---|
| `x86_64-linux` | `x86_64-unknown-linux-gnu` |
| `x86_64-windows` | `x86_64-pc-windows-msvc` |
| `arm64-macos` | `aarch64-apple-darwin` |
| `aarch64-linux` | `aarch64-unknown-linux-gnu` |

`consts.txt` has a line for each target: its name, `ARCH`, `OS`, `FAMILY`, `DLL_PREFIX`, `DLL_SUFFIX`, `DLL_EXTENSION`, `EXE_SUFFIX` and `EXE_EXTENSION`. `ARCH` is that output's `target_arch`. The rest is what `library/std/src/sys/env_consts.rs` of rustc 1.100.0-nightly (8925ea358 2026-08-20) has for the triple, as `rustc -Zunpretty=expanded --target TRIPLE` leaves it.

The two ARM64 targets still have the values of `x86_64-linux`, whose numbers `std` takes and gives there: a program that picks a flag for `open` by macOS's name would give `std` macOS's flag. Their own are here already.

The differences from rustc that are meant are in `targets.sh`, each with its reason. A new target fails the test until it has both.
