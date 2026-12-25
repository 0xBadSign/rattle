#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# A theorem is about x86_64-linux. So a verdict for an ARM64 target says which files for that target it passed over,
# and one for x86_64-linux says nothing and writes the same bytes with those files and without them.
source "$(dirname "$0")/../steps.sh"
library=lib
failed=0

# run STEP CRATE OUTPUT ARGUMENT...
run() {
  "$RATTLE" "$1" --crate-name "$2" --library-crates "$library" --threads 8 --output "$3" "${@:4}"
}

proving() {
  run "$@" "${logic[@]}" --checked-logic "$work/lib.logic"
}

# prove FOLDER OPTION...
prove() {
  local lib=$1/src/lib/lib.rt
  run interface lib "$1/lib.interface" "$lib"
  run codegen-interface lib "$1/lib.codegen-interface" "$lib"
  proving contracts lib "$1/lib.contracts" "$lib" "${@:2}"
  proving theorem lib "$1/lib.theorem" "$lib" --then-typing --contracts "$1/lib.contracts" "${@:2}"
  proving theorem app "$1/app.theorem" "$1/src/app/app.rt" --interface "$1/lib.interface" \
    --codegen-interface "$1/lib.codegen-interface" --contracts "$1/lib.contracts" "${@:2}"
}

# says CASE FOLDER TARGET LINE...: what a verdict prints has to be these lines.
says() {
  proving verdict app "$work/app.$3" "$2/lib.theorem" "$2/app.theorem" --target "$3" 2> "$work/said"
  if ! diff <([ $# = 3 ] || printf '%s\n' "${@:4}") "$work/said"; then
    echo "WRONG NOTE $1"
    failed=1
  fi
}

code() {
  echo "note: the verdict covers this program's MIR, but no theorem covers the $1 code made from it"
}

passed() {
  echo "note: the theorems are about x86_64-linux, and so is this program's MIR; these files for $1 were not read:"
}

run logic lib "$work/lib.logic" "${logic[@]}"
one=$work/one
mkdir -p "$one/src/lib" "$one/src/app/a"
echo '#[lang = "prelude"] pub mod prelude {} pub mod b;' > "$one/src/lib/lib.rt"
echo 'pub fn one() -> u8 { 1 }' > "$one/src/lib/b.rt"
echo 'mod a; mod r#mod; fn main() -> u8 { a::inner::value() }' > "$one/src/app/app.rt"
echo 'pub mod inner;' > "$one/src/app/a.rt"
echo 'pub fn unused() {}' > "$one/src/app/mod.rt"
echo 'pub fn value() -> u8 { lib::b::one() }' > "$one/src/app/a/inner.rt"

prove "$one"
says 'no such files' "$one" x86_64-linux
cp "$work/app.x86_64-linux" "$work/without"
says 'no such files' "$one" arm64-macos "$(code arm64-macos)"
says 'no such files' "$one" aarch64-linux "$(code aarch64-linux)"

# A root file is never replaced, and Windows's file is another target's.
for target in arm64-macos aarch64-linux; do
  for file in lib/b app/app app/a/inner; do
    echo 'this is no source' > "$one/src/$file.$target.rt"
  done
done
echo 'this is no source' > "$one/src/app/a.windows.rt"
echo 'this is no source' > "$one/src/app/a.arm64-macos.rt"
# The file of `r#mod` is no `mod.rs`, whose module has the folder's name.
echo 'this is no source' > "$one/src/app/mod.arm64-macos.rt"
echo 'this is no source' > "$one/src/app.arm64-macos.rt"
says 'x86-64' "$one" x86_64-linux
cmp "$work/app.x86_64-linux" "$work/without"
says 'macOS' "$one" arm64-macos "$(code arm64-macos)" "$(passed arm64-macos)" \
  "    $one/src/app/a.arm64-macos.rt" "    $one/src/app/a/inner.arm64-macos.rt" "    $one/src/app/mod.arm64-macos.rt" \
  '    of the standard library: 1'
says 'ARM64 Linux' "$one" aarch64-linux "$(code aarch64-linux)" "$(passed aarch64-linux)" \
  "    $one/src/app/a/inner.aarch64-linux.rt" '    of the standard library: 1'

# The theorems record the same with the files as without them.
cp "$one/app.theorem" "$work/app.before"
prove "$one"
cmp "$one/app.theorem" "$work/app.before"

# A copy's own file counts too.
cp -R "$one" "$work/two"
rm "$one"/src/app/{a,mod}.arm64-macos.rt "$work/two/src/app/mod.arm64-macos.rt"
says 'a copy' "$work/two" arm64-macos "$(code arm64-macos)" "$(passed arm64-macos)" \
  "    $work/two/src/app/a.arm64-macos.rt" "    $work/two/src/app/a/inner.arm64-macos.rt" \
  "    $one/src/app/a/inner.arm64-macos.rt" '    of the standard library: 2'

prove "$one" --untracked
says 'untracked' "$one" x86_64-linux
says 'untracked' "$one" arm64-macos "$(code arm64-macos)" \
  "note: files for arm64-macos are not looked for beside the sources of \`--untracked\` theorems, which don't record them: 2 of 2"

exit $failed
