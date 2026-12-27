#!/bin/bash
# Copyright 2026 midagedev and Claude Code
# SPDX-License-Identifier: Apache-2.0

# memory32.sh MODULE OUT [OPTION...]: writes a module of the target wasm64-unknown-unknown again, with a memory of 32-bit
# addresses, for engines without memory64. rattle/docs/WEBASSEMBLY.md says what changes. Options go to wasm-opt, such as
# -O3. It needs Binaryen's wasm-opt, 120 or later, on the PATH or in WASM_OPT. Nothing about the new module is proved.
set -euo pipefail

[ $# -ge 2 ] || { echo "usage: memory32.sh MODULE OUT [OPTION...]" >&2; exit 2; }
module=$1 out=$2
shift 2
# What the backend writes, and `multivalue`, without which wasm-opt can't read it.
features=(-mvp --enable-memory64 --enable-simd --enable-bulk-memory
  --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-multivalue)
"${WASM_OPT:-wasm-opt}" "${features[@]}" --memory64-lowering "$@" "$module" -o "$out"
