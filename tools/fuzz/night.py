#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""One night of random programs for a few minutes, with a new seed, and what to keep when something differs.

    python3 tools/fuzz/night.py --rattle PACKAGE/build.sh [--minutes 12] [--date YYYY-MM-DD | --first-seed N] --out DIR

It prints the first seed at once, so that anybody can repeat the night. Every seed gets a plain build, every second seed
gets `-O3`, every fourth gets `-O3 --whole-program`. Optionally interpret every Nth seed. Compare each with rustc.
DIR keeps the sources and report for each difference. The first three seeds with differences go to reduce.py.
DIR/summary.md says what the night did.
Exit status: 0 nothing differed, 1 a difference or a crash, 2 the night cannot be trusted (nothing was compared, rustc refused
programs only, builds were too slow). It opens and uploads nothing: DIR stays on the machine.
"""
import argparse
import datetime
import json
import re
import shlex
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = 10 ** 11        # far above every seed that free_night.py gives to its shards
DAY = 10 ** 6
CHUNK = 8
TABLE = re.compile(r"^\s+(\S.*?)\s+(same|differs|crashed|refused|slow|generator)\s+(\d+)\s*$", re.M)
SEED_LINE = re.compile(r"^seed (\d+): (.*)$", re.M)


def first_seed(date):
    return BASE + (date - datetime.date(2026, 1, 1)).days * DAY


def levels_of(line):
    """[(level, kind)] from the text of a `seed N:` line of run.py."""
    found = re.findall(r"(default|--baseline|-O3 --whole-program|-O3|interp) (same|differs|crashed|refused|slow|generator)", line)
    return [(level, kind) for level, kind in found]


def powershell(command):
    """PowerShell literal strings. cmd.exe can expand %names% even between double quotes."""
    def quote(word):
        return "'" + re.sub(r"['‘’‚‛]", r"\g<0>\g<0>", word) + "'"
    return "& " + " ".join(map(quote, command))


def main(argv=None, runner=subprocess.run, clock=time.monotonic):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--rattle", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--minutes", type=float, default=12)
    parser.add_argument("--reduce-minutes", type=float, default=6, help="for each program that differs (default 6)")
    parser.add_argument("--date")
    parser.add_argument("--first-seed", type=int)
    parser.add_argument("--build-timeout", type=float, default=240)
    parser.add_argument("--run-timeout", type=float, default=30)
    parser.add_argument("--interp-every", type=int, default=0, metavar="N", help="also interpret every Nth seed")
    parser.add_argument("--std-mir", type=Path, help="library .rtm files made by mir.py")
    options = parser.parse_args(argv)
    if options.interp_every < 0:
        parser.error("--interp-every must be nonnegative")

    show = powershell if sys.platform == "win32" else shlex.join
    shell = " in PowerShell" if sys.platform == "win32" else ""
    common = ["--rattle", str(options.rattle), "--build-timeout", str(options.build_timeout), "--run-timeout", str(options.run_timeout)]
    library = ["--std-mir", str(options.std_mir)] if options.std_mir else []
    run = [sys.executable, "-B", str(HERE / "run.py"), *common, "--out", str(options.out / "found")]
    levels = ["--o3-every", "2", "--whole-program-every", "4"]
    if options.interp_every:
        levels += ["--interp-every", str(options.interp_every), *library]

    date = datetime.date.fromisoformat(options.date) if options.date else datetime.datetime.now(datetime.timezone.utc).date()
    start = options.first_seed if options.first_seed is not None else first_seed(date)
    if start < 0:
        parser.error("--first-seed must be nonnegative")
    options.out.mkdir(parents=True, exist_ok=True)
    repeat = [*run, "--start", str(start), "--seeds", "N", *levels]
    print(f"seeds from {start} on. To repeat{shell}: {show(repeat)}", flush=True)
    began, longest, seeds = clock(), 0.0, 0
    counts, differing, status, log = {}, [], 0, open(options.out / "log.txt", "a", encoding="utf-8", newline="\n")
    while clock() - began + 1.5 * longest < options.minutes * 60:
        t0 = clock()
        offset = ["--interp-offset", str(seeds)] if options.interp_every else []
        done = runner([*run, "--start", str(start + seeds), "--seeds", str(CHUNK), *levels, *offset],
                      capture_output=True, encoding="utf-8", errors="replace")
        longest = max(longest, clock() - t0)
        log.write(done.stdout + done.stderr)
        log.flush()
        if done.returncode not in (0, 1, 2) or (done.returncode and not TABLE.search(done.stdout)):
            print(f"run.py ended with status {done.returncode}: see {options.out / 'log.txt'}", flush=True)
            status = 2
            break
        for level, kind, n in TABLE.findall(done.stdout):
            counts[f"{level} {kind}"] = counts.get(f"{level} {kind}", 0) + int(n)
        for seed, text in SEED_LINE.findall(done.stdout):
            bad = [(level, kind) for level, kind in levels_of(text) if kind in ("differs", "crashed")]
            if bad:
                # Keep one level per seed. A crash at another level must not hide a difference.
                level, kind = next((item for item in bad if item[1] == "differs"), bad[0])
                differing.append((int(seed), level, kind))
        seeds += CHUNK
    log.close()
    compared = sum(n for key, n in counts.items() if key.rsplit(" ", 1)[1] in ("same", "differs"))
    reductions = []
    for seed, level, kind in differing:
        if len(reductions) == 3:
            break
        folder = options.out / "found" / f"seed-{seed}"
        if kind == "differs" and (folder / "p.rs").is_file():
            command = [sys.executable, "-B", str(HERE / "reduce.py"), *common, "--file", str(folder / "p.rs"),
                       f"--level={level}", "--out", str(folder / "reduced"), "--max-minutes", str(options.reduce_minutes)]
            if level == "interp":
                command += library
            done = runner(command, capture_output=True, encoding="utf-8", errors="replace")
            reductions.append(show(command))
            (folder / "reduce.txt").write_text(done.stdout + done.stderr, encoding="utf-8", newline="\n")
    if differing:
        status = 1
    elif status == 0 and (compared == 0 or any(key.endswith(" slow") for key in counts)):
        status = 2
    summary = [f"## Random programs against rustc, {date}", "",
               f"First seed {start}; {seeds} programs; {compared} builds compared with rustc's.",
               "", "| level and kind | builds |", "|---|---|"] + [f"| {key} | {n} |" for key, n in sorted(counts.items())]
    if differing:
        seed, level, _ = differing[0]
        replay = [*run, "--start", str(seed), "--seeds", "1"]
        if level == "interp":
            replay += ["--interp-every", "1", *library]
        elif level == "-O3":
            replay += ["--o3-every", "1"]
        elif level == "-O3 --whole-program":
            replay += ["--whole-program-every", "1"]
        summary += ["", "**A difference.** Seeds: " + ", ".join(f"{s} ({level}, {kind})" for s, level, kind in differing) +
                    ". The folder holds each program, its report, and the reduced program where reduce.py got that far.",
                    f"To repeat one{shell}: `{show(replay)}`."]
        if reductions:
            summary += ["", f"To repeat the reductions{shell}:"] + [f"- `{command}`" for command in reductions]
    (options.out / "summary.md").write_text("\n".join(summary) + "\n", encoding="utf-8", newline="\n")
    (options.out / "result.json").write_text(json.dumps({"first_seed": start, "seeds": seeds, "counts": counts, "differing": differing,
                                                         "status": status}, indent=1), encoding="utf-8", newline="\n")
    print("\n".join(summary))
    return status


if __name__ == "__main__":
    sys.exit(main())
