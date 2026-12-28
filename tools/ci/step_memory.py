#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Which proof steps take more memory than Bazel reserves for them (rattle/bazel/proofs.bzl)?

    cd rattle
    python3 ../tools/ci/step_memory.py //tests/dialect/...                     # builds the targets and watches their steps
    python3 ../tools/ci/step_memory.py --option=--define=checked=off TARGET..  # any option of `bazel build`

Bazel starts a step when the memory that it reserves is free, and doesn't look at what it takes then. So a step that reserves too
little can end a machine with 16 GB in a kill by the kernel, at a time that depends on what runs beside it. This reads the peak
of every step that runs (VmHWM in /proc), compares it with the reservation in `bazel aquery`, and exits with 1 if one is above it. The
remedy is the crate's `proof_megabytes`, which it prints.

A step that Bazel has done already doesn't run, so it isn't measured: the last line says how many were. Linux only, standard library only.
"""
import argparse
import os
import re
import subprocess
import sys
import threading
import time

STEPS = ("contracts", "theorem", "typing", "verdict")
# How often the processes are read, in seconds. A step runs for a second or more, and VmHWM is its highest value so far.
EVERY = 0.03
# A process is a shell or a sandbox at first and becomes the compiler, so its command line is read this many times.
LOOKS = 10
# What `proof_megabytes` should have above the peak, and what it is rounded up to.
MARGIN, ROUND = 1.2, 100


def step_of(words):
    """The kind of step and the output of a compiler's command line, or None."""
    for before, word in zip(words, words[1:]):
        if word in STEPS and os.path.basename(before) == "rattle" and "--output" in words[:-1]:
            return word, words[words.index("--output") + 1]
    return None


def peak_of(status):
    """The peak in MB in the text of /proc/PID/status. A process that has ended has none."""
    found = re.search(r"^VmHWM:\s+(\d+) kB", status, re.M)
    return int(found[1]) * 1024 / 1e6 if found else 0


class Watch(threading.Thread):
    """Reads the peaks of the steps that run below `folder`, Bazel's output base, until it is stopped."""

    def __init__(self, folder, proc="/proc"):
        super().__init__(daemon=True)
        self.folder, self.proc = os.path.realpath(folder) + "/", proc
        self.steps, self.looks, self.peaks, self.ended = {}, {}, {}, threading.Event()

    def look(self):
        there = {name for name in os.listdir(self.proc) if name.isdigit()}
        self.steps = {name: step for name, step in self.steps.items() if name in there}
        self.looks = {name: self.looks.get(name, 0) + 1 for name in there}
        for name in there:
            try:
                if name not in self.steps and self.looks[name] <= LOOKS:
                    with open(f"{self.proc}/{name}/cmdline", "rb") as f:
                        step = step_of(f.read().decode("utf-8", "replace").split("\0"))
                    if step and os.readlink(f"{self.proc}/{name}/cwd").startswith(self.folder):
                        self.steps[name] = step
                if name in self.steps:
                    with open(f"{self.proc}/{name}/status") as f:
                        peak = peak_of(f.read())
                    self.peaks[self.steps[name]] = max(peak, self.peaks.get(self.steps[name], 0))
            except OSError:
                continue

    def run(self):
        while not self.ended.wait(EVERY):
            self.look()


def reservations(text):
    """Each output's target and reservation in MB, from the text of `bazel aquery`."""
    found = {}
    for action in re.split(r"^action ", text, flags=re.M):
        target = re.search(r"^\s+Target: (\S+)", action, re.M)
        outputs = re.search(r"^\s+Outputs: \[(.*)\]", action, re.M)
        memory = re.search(r"resources:memory:(\d+)", action)
        if target and outputs and memory:
            for output in outputs[1].split(", "):
                found[output] = target[1], int(memory[1])
    return found


def report(peaks, reserved):
    """The lines to print, and how many steps are above their reservation."""
    lines, above, unknown = [], 0, 0
    for kind in STEPS:
        mine = sorted(((peak, output) for (step, output), peak in peaks.items() if step == kind), reverse=True)
        if mine:
            lines.append(f"{kind}: {len(mine)} steps, the highest peaks {', '.join('%d' % peak for peak, _ in mine[:3])} MB")
        for peak, output in mine:
            if output not in reserved:
                unknown += 1
                continue
            target, memory = reserved[output]
            if peak > memory:
                above += 1
                needed = -int(-peak * MARGIN // ROUND) * ROUND
                lines.append(f"  {target}: its {kind} took {peak:.0f} MB and reserves {memory}. Set proof_megabytes = {needed}")
    if unknown:
        lines.append(f"{unknown} steps have no reservation in `bazel aquery`, so they are not judged")
    lines.append(f"{len(peaks)} steps ran and were measured, {above} took more than they reserve")
    return lines, above + unknown


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bazel", default="bazel", help="the command to call")
    parser.add_argument("--option", action="append", default=[], help="an option of `bazel build`, as --option=--jobs=4")
    parser.add_argument("targets", nargs="+")
    args = parser.parse_args()
    if not sys.platform.startswith("linux"):
        sys.exit("step_memory.py reads /proc, so it needs Linux")

    base = subprocess.run([args.bazel, "info", "output_base"], stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
    watch = Watch(base)
    watch.start()
    built = subprocess.run([args.bazel, "build", *args.option, "--", *args.targets]).returncode
    watch.ended.set()
    watch.join()

    query = 'mnemonic("Rattle(%s)", deps(%s))' % ("|".join(step.title() for step in STEPS), " + ".join(args.targets))
    text = subprocess.run([args.bazel, "aquery", *args.option, query], stdout=subprocess.PIPE, text=True, check=True).stdout
    lines, wrong = report(watch.peaks, reservations(text))
    print("\n".join(lines))
    if not watch.peaks:
        print("No proof step ran, so nothing was measured. `bazel clean` has them run again.")
    sys.exit(built or (1 if wrong else 0))


if __name__ == "__main__":
    main()
