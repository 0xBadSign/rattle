// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

import fs from "node:fs";

/** Makes `dir` for this user alone, or takes the one that is there if it is this user's and nobody else can write into it. */
export function ownDir(dir) {
  try {
    fs.mkdirSync(dir, { mode: 0o700 });
  } catch (e) {
    if (e.code !== "EEXIST") throw e;
  }
  const said = fs.lstatSync(dir);
  const mine = process.getuid === undefined || (said.uid === process.getuid() && (said.mode & 0o022) === 0);
  if (!said.isDirectory() || !mine) {
    throw new Error(`${dir} is not a folder of this user's alone: remove it, or name another with --cache or --native-cache`);
  }
  return dir;
}
