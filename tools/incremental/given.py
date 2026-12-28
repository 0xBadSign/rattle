# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Finds a finished compiler to start from, and says how well it fits the checkout.

What a compiler was built from is in what `rattle --version` prints. One that says nothing, or that it was built from changed
sources, is used only if `--compiler` names it.
"""
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

from crates import Failed, environment
from store import File, key_of, sha256_of

COMPILER_PY = Path(__file__).resolve().parents[1] / "ci" / "compiler.py"
VERSION = re.compile(r"^rattle (.+) \(commit (\S+), target (\S+)\)$", re.M)
COMMIT = re.compile(r"^[0-9a-f]{40}$")
# What a finished compiler is built from, but for the library: with other files of these, the checkout needs a compiler of its own.
COMPILER_PATHS = ("rattle/compiler", "rattle/logic", "rattle/bazel", "rattle/bootstrap", "rattle/bootstrap.sh", "antt", "x86-model",
                  ":(exclude)rattle/compiler/**/tests/**", ":(exclude)rattle/compiler/**/proofs/**", ":(exclude)rattle/compiler/**/specs/**",
                  ":(exclude)antt/docs/**", ":(exclude)antt/mathlib/**", ":(exclude)**/*.md")
SOURCE_PATHS = (*COMPILER_PATHS, "rattle/library")
# How many commits of main to ask for: each keeps its compiler for a day only.
TRIES = 5


def git(root, *words):
    """What git prints, or None if it fails, as where there is no git or no such commit."""
    try:
        done = subprocess.run(["git", *words], cwd=root, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", check=False)
    except OSError:
        return None
    return done.stdout if done.returncode == 0 else None


class Given:
    """A finished compiler. `distance` is how many commits that touch its sources lie between it and the checkout, if git knows."""

    def __init__(self, path, place, commit, distance=None, is_ancestor=False):
        self.path, self.place, self.commit = Path(path), place, commit
        self.distance, self.is_ancestor = distance, is_ancestor
        self.file = None

    def rank(self):
        return (not self.is_ancestor, self.distance is None, self.distance or 0)

    def describe(self):
        text = f"{self.path} ({self.place}), built from {self.commit[:12] if COMMIT.match(self.commit) else self.commit}"
        if self.distance is None:
            return text + ". This repository doesn't know that commit, so nothing says whether it fits these sources"
        if not self.is_ancestor:
            return text + ", which is not below your commit. It fits only if it knows all that these sources use"
        if self.distance:
            return text + f", {self.distance} commit{'s' * (self.distance != 1)} to the compiler or the library before yours"
        return text + ", the last commit to the compiler or the library before yours"


def version_of(path):
    """The commit that a compiler says it was built from, or None if this is no compiler that runs here."""
    try:
        done = subprocess.run([str(path), "--version"], env=environment(), stdin=subprocess.DEVNULL, capture_output=True, text=True,
                              errors="replace", timeout=20, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    found = VERSION.search(done.stdout)
    return found[2] if found else None


def judge(root, path, place, commit):
    given = Given(path, place, commit)
    if COMMIT.match(commit) and git(root, "cat-file", "-e", f"{commit}^{{commit}}") is not None:
        given.is_ancestor = git(root, "merge-base", "--is-ancestor", commit, "HEAD") is not None
        count = git(root, "rev-list", "--count", f"{commit}...HEAD", "--", *SOURCE_PATHS)
        given.distance = int(count) if count else None
    return given


def places(root, store):
    """(path, what it is) of each place where a finished compiler may be."""
    yield Path(root, "rattle/build/rattle"), "this checkout's own"
    for line in (git(root, "worktree", "list", "--porcelain") or "").splitlines():
        if line.startswith("worktree "):
            yield Path(line[len("worktree "):], "rattle/build/rattle"), "another worktree's"
    for path in sorted((store.folder / "given").glob("*/rattle")):
        yield path, "downloaded before"
    homes = [Path.home() / ".rattle"]
    if os.environ.get("RATTLE_HOME"):
        homes.insert(0, Path(os.environ["RATTLE_HOME"]))
    seen_homes = []
    for home in homes:
        if home in seen_homes:
            continue
        seen_homes.append(home)
        for path in (home / "current/rattle", *sorted(home.glob("versions/*/rattle")), *sorted(home.glob("toolchains/*/rattle"))):
            yield path, "an installed release"
    found = shutil.which("rattle")
    if found:
        yield Path(found), "on your PATH"


def found_on_this_machine(root, store, say):
    seen, found = set(), []
    for path, place in places(root, store):
        real = os.path.realpath(path)
        if real in seen or not os.path.isfile(real):
            continue
        seen.add(real)
        commit = version_of(real)
        if commit is None:
            continue
        if not COMMIT.match(commit):
            say(f"not taken: {path} says that it was built from `{commit}`, not from a commit; `--compiler` can still name it")
            continue
        found.append(judge(root, real, place, commit))
    return sorted(found, key=Given.rank)


def download(root, store, say):
    """main's compiler for the commit that this work is based on, or for one shortly before; else the one that CI starts from."""
    base = (git(root, "merge-base", "HEAD", "origin/main") or git(root, "rev-parse", "HEAD") or "").strip()
    commits = (git(root, "log", "--first-parent", "--format=%H", "-n", str(TRIES), base, "--", *SOURCE_PATHS) or "").split() if base else []
    tries = [["fetch-main", "--rev", commit] for commit in commits]
    said = ""
    for words in [*tries, ["fetch"]]:
        folder = store.scratch()
        out = folder / "rattle"
        say(f"asking for a finished compiler: compiler.py {' '.join(words)}")
        done = subprocess.run([sys.executable, "-B", str(COMPILER_PY), *words, "--out", str(out)], cwd=root, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", check=False)
        if done.returncode == 0 and version_of(out):
            place = store.folder / "given" / sha256_of(out)[:16] / "rattle"
            place.parent.mkdir(parents=True, exist_ok=True)
            os.replace(out, place)
            return judge(root, place, "downloaded", version_of(place))
        said = (done.stdout.strip().splitlines() or [""])[-1]
    raise Failed("no finished compiler is on this machine, and none could be downloaded: " + said)


def find(root, store, say, named=None, offline=False):
    """The compiler to start from, as a file of the store, so that replacing the original doesn't disturb a build."""
    if named:
        commit = version_of(named)
        if commit is None:
            raise Failed(f"{named} isn't a compiler that runs on this machine")
        given = judge(root, os.path.realpath(named), "named by --compiler", commit)
    else:
        there = found_on_this_machine(root, store, say)
        if there:
            given = there[0]
        elif offline:
            raise Failed("no finished compiler is on this machine. Without --offline, one is downloaded")
        else:
            given = download(root, store, say)
    given.file = keep(store, given.path)
    return given


def keep(store, path):
    sha = sha256_of(path)
    key = key_of(["given", sha])
    kept = store.find(key)
    if kept and kept["compiler"].sha == sha:
        return kept["compiler"]
    scratch = store.scratch()
    copy = scratch / "given.compiler"
    shutil.copyfile(path, copy)
    kept = store.put(key, {"compiler": copy})
    shutil.rmtree(scratch, ignore_errors=True)
    # The file may have been replaced since it was hashed. The copy has a hash of its own, which is what counts.
    return File(kept["compiler"].path, kept["compiler"].sha)


def compiler_changes(root, given):
    """The files of the compiler that differ from those that the given one was built from. None if that can't be told."""
    if given.distance is None:
        return None
    flagged = git(root, "ls-files", "-v", "--", *COMPILER_PATHS)
    changed = git(root, "diff", "--name-only", "--no-renames", given.commit, "--", *COMPILER_PATHS)
    added = git(root, "ls-files", "--others", "--exclude-standard", "--", *COMPILER_PATHS)
    if None in (flagged, changed, added):
        return None
    # git shows no change in a file that is marked `assume-unchanged` or `skip-worktree`.
    hidden = [line[2:] for line in flagged.splitlines() if line[:1].islower() or line[:1] == "S"]
    return sorted({*changed.splitlines(), *added.splitlines(), *hidden})
