#!/bin/bash
# Copyright 2026 midagedev and Claude Code
# SPDX-License-Identifier: Apache-2.0

# memory32.sh OUT: OUT is what run.sh filled. Gives its modules a memory of 32-bit addresses with tools/memory32.sh, as
# they are and with -O3, and runs their tests again. It needs Node.js and Binaryen's wasm-opt, and no compiler. With a
# NODE that has no memory64, such as version 20, it also shows that such an engine runs them.
set -euo pipefail

out=$(realpath "$1")
cd "$(dirname "$0")/../.."
new=$(mktemp -d)
trap 'rm -rf "$new"' EXIT

for level in "" -O3; do
  echo "wasm-opt ${level:-without a level}"
  for name in wasm_cases exports imports e2e; do
    tools/memory32.sh "$out/$name.wasm" "$new/$name.wasm" ${level:+"$level"}
  done
  # It compares with the module of run.sh, which a NODE without memory64 can't load.
  timeout 300 node tests/wasm/memory32.mjs "$out/wasm_cases.wasm" "$new/wasm_cases.wasm" "$out/expected.txt" \
    "$new/e2e.wasm"
  for name in exports imports e2e; do timeout 300 "${NODE:-node}" "tests/wasm/$name.mjs" "$new/$name.wasm"; done
done
