// Copyright 2026 midagedev and Claude Code
// SPDX-License-Identifier: Apache-2.0

// node memory32.mjs MODULE NARROW EXPECTED BLOCKS: MODULE is the one that check.mjs takes, and NARROW is what
// tools/memory32.sh made of it. BLOCKS is what it made of e2e.mjs's module. NARROW has to give the native program's numbers, stop where MODULE stops, and differ only
// in what rattle/docs/WEBASSEMBLY.md says.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [wide, narrow] = process.argv.slice(2, 4).map((path) => new WebAssembly.Module(readFileSync(path)));
const start = (module) => new WebAssembly.Instance(module).exports;
const ends = (action) => {
  try {
    return action();
  } catch (error) {
    if (error instanceof WebAssembly.RuntimeError || error instanceof RangeError) return "stops";
    throw error;
  }
};
const report = ({ memory, report, report_bytes }) =>
  new TextDecoder().decode(new Uint8Array(memory.buffer, Number(report.value), Number(report_bytes.value)));

assert.deepEqual(WebAssembly.Module.exports(narrow), WebAssembly.Module.exports(wide));
assert.deepEqual(WebAssembly.Module.imports(narrow), []);

const lines = readFileSync(process.argv[4], "utf8").trim().split("\n").map((line) => line.split(" "));
const cases = start(narrow);
assert.equal(new Set(lines.map(([index]) => index)).size, cases.count());
for (const [index, seed, value, ...name] of lines) {
  const got = ends(() => BigInt.asUintN(64, cases.run(Number(index), BigInt(seed))).toString());
  assert.equal(got, value, `${name.join(" ")}, seed ${seed}: ${report(cases)}`);
}

// 6 is an endless recursion.
for (let how = 0; how <= 6; how++) {
  const [first, second] = [wide, narrow].map((module) => {
    const exports = start(module);
    const end = ends(() => exports.stops(how));
    return [end, report(exports)];
  });
  assert.deepEqual(second, first, `stops(${how})`);
}

// `read` takes the 8 bytes at `at` + 16 * `index` + 8.
const reads = [wide, narrow].map((module) => {
  const exports = start(module);
  // The page's side of the memory has changed too: its size is a number, not a BigInt.
  exports.memory.grow(module === wide ? 1n : 1);
  const end = BigInt(exports.memory.buffer.byteLength);
  new DataView(exports.memory.buffer).setBigUint64(Number(end) - 8, 77n, true);
  const read = (at, index = 0n) => ends(() => exports.read(at, index));
  return {
    last: read(end - 16n),
    lastByIndex: read(end - 48n, 2n),
    oneByteBeyond: read(end - 15n),
    beyondByOffset: read(end - 8n),
    beyondByIndex: read(end - 16n, 1n),
    // The narrow module drops the high half of an address. So this one is no longer stopped, and the page says so.
    fourGibAbove: read(end - 16n + (1n << 32n)),
  };
});
const same = { last: 77n, lastByIndex: 77n, oneByteBeyond: "stops", beyondByOffset: "stops", beyondByIndex: "stops" };
assert.deepEqual(reads, [{ ...same, fourGibAbove: "stops" }, { ...same, fourGibAbove: 77n }]);

// A full memory stops the program, and gives no block that isn't there.
const blocks = start(new WebAssembly.Module(readFileSync(process.argv[5])));
assert.equal(typeof ends(() => blocks.reserve(1n << 20n)), "bigint");
assert.equal(ends(() => blocks.reserve(1n << 30n)), "stops");
console.log(`${lines.length} numbers, 7 ways to stop and ${Object.keys(reads[0]).length} addresses with 32 bits: ok`);
