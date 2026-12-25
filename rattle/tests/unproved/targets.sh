#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# Checks that `--target x86_64-windows` lets a file NAME.windows.rt stand in for NAME.rt, that the default target
# reads what it always read, and that a step which makes or checks a proof refuses the target, and the interfaces made
# for it or for an ARM64 target.
set -euo pipefail

rattle=$(realpath -s "$RATTLE")
core=$(realpath -s "$(dirname "$0")/../../library/core/src/lib.rt")
mkdir -p "$1"/{plain,twin}
cd "$1"

# step STEP CRATE ARGUMENT...
step() {
    "$rattle" "$1" --crate-name "$2" --library-crates core --output "$2.$1" "${@:3}"
}

# refuses MESSAGE STEP ARGUMENT...
refuses() {
    ! step "$2" app "${@:3}" 2> errors && grep -qF "$1" errors || { echo "$2 should say: $1"; cat errors; exit 1; }
}

step interface core "$core"
step codegen-interface core "$core"
below=(--interface ../core.interface --codegen-interface ../core.codegen-interface)

for folder in plain twin; do
    echo 'mod a; fn main() -> u8 { a::value() }' > $folder/app.rt
    echo 'pub fn value() -> u8 { 1 }' > $folder/a.rt
done
echo 'pub fn value() -> u8 { 2 }' > twin/a.windows.rt

# mir FOLDER OUTPUT [OPTION...]. It runs in the folder, so that the files have the same names in each.
mir() {
    (cd "$1" && "$rattle" mir --crate-name app --library-crates core "${@:3}" "${below[@]}" --output "../$2" app.rt)
}

mir plain plain.linux
mir twin twin.linux
mir plain plain.windows --target x86_64-windows
mir twin twin.windows --target x86_64-windows
mir twin twin.explicit --target x86_64-linux

# The default target does not read a twin, so it gives what it gives with none.
cmp plain.linux twin.linux
cmp twin.linux twin.explicit
# With no twin, the Windows target reads the same files.
cmp plain.linux plain.windows
# With one, it reads the twin.
if cmp -s twin.linux twin.windows; then echo "the Windows target read the same files as Linux"; exit 1; fi

# Only a `rattle` that runs on Windows builds for Windows (tests/windows/build), so this one refuses the target, names
# the program that links for Windows, and leaves no file.
step build app --unproved "core=$core" app=twin/app.rt,core
chmod +x app.build
status=0
./app.build || status=$?
[[ $status == 1 ]]
rm app.build
for level in "" --baseline -O3 "--incremental"; do
    refuses 'link_windows' build --unproved --target x86_64-windows $level "core=$core" app=twin/app.rt,core
    [[ ! -e app.build ]]
done

# A step that makes or checks a proof refuses it, and says why.
for proof in contracts theorem; do
    refuses 'makes or checks a proof' $proof --target x86_64-windows twin/app.rt
done
for proof in typing verdict logic; do
    refuses 'makes or checks a proof' $proof --target x86_64-windows
done
# So does a step that reads no source.
refuses 'reads no source' export --target x86_64-windows plain.linux
# `object` takes it only with a back end that makes Windows code, and says so.
refuses 'only with `--baseline` or `-O3`' object --target x86_64-windows plain.linux
# The only other target is Linux.
refuses 'unknown target `x86_64-macos`' mir --target x86_64-macos twin/app.rt

# An interface or bodies say it if they were made for another target, or over one that was, and every step that reads one for a proof refuses it. Else a proof about
# Linux would have Windows's values. One for Linux says nothing of its target.
mkdir values && cd values
echo 'pub mod own; pub use own::VALUE; pub const fn value() -> u8 ensures { result ≡ 1 } { 1 }' > low.rt
echo 'pub const VALUE: u8 = 1;' > own.rt
echo 'pub const VALUE: u8 = 2;' | tee own.windows.rt own.arm64-macos.rt > own.aarch64-linux.rt
echo 'pub fn array() -> [u8; low::VALUE as usize] { [0; low::VALUE as usize] }' > middle.rt
echo 'fn main() -> u8 ensures { result ≡ 2 } { low::VALUE } #[cfg(test)] mod tests { #[test] fn holds() {} }' > app.rt

# interfaces NAME CRATE [OPTION...] writes NAME.rti, NAME.rtc and NAME.rtb, and NAME.alone.rtc by the step of its own.
interfaces() {
    "$rattle" interface --crate-name "$2" "${below[@]}" "${@:3}" --output "$1.rti" --codegen-output "$1.rtc" "$2.rt"
    "$rattle" codegen-interface --crate-name "$2" "${below[@]}" "${@:3}" --output "$1.alone.rtc" "$2.rt"
    "$rattle" bodies --crate-name "$2" --library-crates core "${below[@]}" "${@:3}" --output "$1.rtb" --export-output "$1.rtg" "$2.rt"
}

# says FILE LINE: the file's first line, without the compiler's hash.
says() {
    [[ $(LC_ALL=C head -n 1 "$1" | LC_ALL=C cut -d' ' -f3-) == "$2" ]] || { echo "$1 should say: $2"; head -n 1 "$1"; exit 1; }
}

# for_target NAME "TARGET [over TARGET]"
for_target() {
    says "$1.rti" "interface${2:+ for $2}"
    says "$1.rtc" "codegen-interface${2:+ for $2}"
    says "$1.alone.rtc" "codegen-interface${2:+ for $2}"
    says "$1.rtb" "bodies${2:+ for $2}"
    says "$1.rtg" "bodies${2:+ for $2}"
    "$rattle" export --crate-name "$1" --output again.rtg "$1.rtb"
    says again.rtg "bodies${2:+ for $2}"
}

over() { below=(--interface ../core.interface --codegen-interface ../core.codegen-interface "$@"); }
over
interfaces linux low
interfaces explicit low --target x86_64-linux
cmp linux.rti explicit.rti
cmp linux.rtc explicit.rtc
cmp linux.rtb explicit.rtb
for_target linux ""
over --interface linux.rti --codegen-interface linux.rtc
interfaces over_linux middle
for_target over_linux ""
# A pipe can be read once only.
for file in interface codegen-interface; do
    "$rattle" $file --crate-name low --library-crates core --interface <(cat ../core.interface) \
        --codegen-interface <(cat ../core.codegen-interface) --output piped.$file low.rt
done
cmp linux.rti piped.interface
cmp linux.alone.rtc piped.codegen-interface
# Neither a target that no compiler has nor one that says it is for Linux is known.
for word in x86_64-plan9 x86_64-linux; do
    { echo "$(LC_ALL=C head -n 1 linux.rti) for $word"; LC_ALL=C tail -n +2 linux.rti; } > "$word.rti"
    refuses "is the wrong kind of file: expected \`interface\`, found \`interface for $word\`" \
        mir --interface ../core.interface --interface "$word.rti" app.rt
done

# proof_refuses KIND FILE "TARGET [over TARGET]" ARGUMENT...: `theorem --tests` reads the interfaces before it needs any
# logic. `contracts`, and `theorem` without it, read them by the same function, but later.
proof_refuses() {
    refuses "error: $2 is the \`$1 for $3\`, and every proof is about \`x86_64-linux\`" theorem --tests "${@:4}" app.rt
}
core_=(--interface ../core.interface --codegen-interface ../core.codegen-interface)

for other in x86_64-windows arm64-macos aarch64-linux; do
    "$rattle" interface --target $other --crate-name core --library-crates core --output own_core.rti --codegen-output own_core.rtc "$core"
    says own_core.rti "interface for $other"
    below=(--interface own_core.rti --codegen-interface own_core.rtc)
    interfaces own low --target $other
    for_target own $other
    over
    interfaces other low --target $other
    for_target other "$other over x86_64-linux"
    # What is made over such an interface for Linux may have its values, so it says both, whichever of the two files tells.
    over --interface other.rti --codegen-interface other.rtc
    interfaces over_other middle
    for_target over_other "x86_64-linux over $other"
    over --interface linux.rti --codegen-interface other.rtc
    interfaces over_layouts middle
    for_target over_layouts "x86_64-linux over $other"
    proof_refuses interface own.rti $other "${core_[@]}" --interface own.rti --codegen-interface linux.rtc
    proof_refuses interface other.rti "$other over x86_64-linux" "${core_[@]}" --interface other.rti --codegen-interface linux.rtc
    proof_refuses codegen-interface other.rtc "$other over x86_64-linux" "${core_[@]}" --interface linux.rti --codegen-interface other.rtc
    proof_refuses interface over_other.rti "x86_64-linux over $other" "${core_[@]}" --interface linux.rti --codegen-interface linux.rtc \
        --interface over_other.rti --codegen-interface over_other.rtc
    proof_refuses interface other.rti "$other over x86_64-linux" --if-io-tests other.rti
    # A step that leads to no proof takes them, as ever: this one is for x86-64 Linux.
    step object app --baseline "${core_[@]}" --interface other.rti --codegen-interface other.rtc app.rt
done
