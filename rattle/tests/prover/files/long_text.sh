#!/bin/bash
# Copyright 2026 The Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# A text of one megabyte proves, in its own crate and in one that uses it, and one byte more is refused with advice.
# A proof has sixteen bytes of a text in one number, so it is also tested that each byte keeps its place.
source "$(dirname "$0")/../steps.sh"
library=std

proving_step() {
  step "$@" "${logic[@]}" --checked-logic "$work/std.logic" --untracked
}

# text BYTES: lines that all differ. A `&str` would need all of core, and has its bytes in the same kind of table.
text() {
  awk -v left="$1" 'BEGIN {
    while (left) {
      line = "row " ++row ": size " (row * 7919) % 104729 ", <b>" (row * 31) % 977 "</b>. "
      if (length(line) > left) line = sprintf("%" left "s", "")
      printf "%s", line
      left -= length(line)
    }
  }'
}

# prove CRATE DEPENDENCY...: from $work/CRATE.rt
prove() {
  local crate=$1 name interfaces=() contracts=()
  local source=$work/$crate.rt
  for name in "${@:2}"; do
    interfaces+=(--interface "$work/$name.interface")
    contracts+=(--contracts "$work/$name.contracts")
  done
  step interface "$crate" "$source" "${interfaces[@]}" &&
    proving_step contracts "$crate" "$source" "${interfaces[@]}" "${contracts[@]}" &&
    proving_step theorem "$crate" "$source" "${interfaces[@]}" "${contracts[@]}" --contracts "$work/$crate.contracts" \
      --antt "Lib.antt=$work/Lib.antt"
}

# types CRATE DEPENDENCY...: the check of the types of its MIR
types() {
  local name inputs=()
  for name in "${@:2}"; do inputs+=(--contracts "$work/$name.contracts"); done
  proving_step typing "$1" "${inputs[@]}" "$work/$1.theorem"
}

# refused MESSAGE COMMAND...
refused() {
  if ! fails "${@:2}" || ! grep -qF -- "$1" "$work/errors"; then
    echo "expected the refusal: $1"
    cut -c1-300 "$work/errors"
    exit 1
  fi
}

step logic std "${logic[@]}"
echo 'pub from native.List use lengths as default_tactic' > "$work/Lib.antt"
echo '#[lang = "prelude"] pub mod prelude {}' > "$work/std.rt"
prove std

# So many bytes that one number takes all, all but one, or all and one more.
for bytes in abcdefghijklmno abcdefghijklmnop abcdefghijklmnopq; do
  last=$((${#bytes} - 1))
  code=$(printf '%d' "'${bytes:last}")
  echo "const TABLE: &[u8; ${#bytes}] = b\"$bytes\";
pub fn first() -> u8 ensures { result ≡ 97 } { TABLE[0] }
pub fn last() -> u8 ensures { result ≡ $code } { TABLE[$last] }" > "$work/short.rt"
  prove short std
  types short std
  sed -i "s/result ≡ $code/result ≡ 97/" "$work/short.rt"
  refused "last" prove short std
done

echo "pub const TEXT: &[u8; 1048576] = b\"$(text 1048576)\";
pub fn page() -> &'static [u8; 1048576] { TEXT }" > "$work/long.rt"
prove long std
types long std

echo "pub fn page() -> &'static [u8; 1048576] { long::TEXT }" > "$work/app.rt"
prove app std long
types app std long

echo "pub const TEXT: &[u8; 1048577] = b\"$(text 1048577)\";
pub fn page() -> &'static [u8; 1048577] { TEXT }" > "$work/over.rt"
refused 'at most 1,048,576 bytes in a string' prove over std
