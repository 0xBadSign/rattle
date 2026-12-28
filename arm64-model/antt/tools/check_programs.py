#!/usr/bin/env python3
# Copyright 2026 Rattle Foundation contributors
# SPDX-License-Identifier: Apache-2.0
"""Builds the two small programs of programs/main42 with a Rattle compiler and checks that the bytes of their functions are the ones that the
theorems of src/Main42*.antt, src/Sum*.antt and src/Largest*.antt are about.

    RATTLE=/path/to/rattle RATTLE_FAULTY=/path/to/older/rattle python3 -I tools/check_programs.py [--target aarch64-linux|arm64-macos]

The theorems are about the words in src/Main42.antt, src/Main42Mac.antt, src/SumCode.antt, src/SumFixedCode.antt, src/LargestCode.antt and src/LargestFixedCode.antt. Those words were read out of files that a compiler wrote
(tools/extract_program.py). This check writes the files again with the compiler you give it and compares: if the ARM64 backend changes what it writes
for these programs, this fails, and the theorems are then about old bytes until `extract_program.py write` is run again and the proofs are checked.
No compiled file is kept in the repository.

The compiler must have the real ARM64 backend (the stand-in on Linux says "built without the ARM64 backend" and this check is then skipped, exit 0,
and says so). The library is taken from `rattle/library` of this checkout (or LIBRARY=...)."""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CASES = {
    # (source, name of the words, module, which compiler): "mended" is $RATTLE; "faulty" is $RATTLE_FAULTY, a compiler from before the mend of #192
    "aarch64-linux": [("main.rt", "main", "src/Main42.antt", "mended"), ("sum.rt", "sumFixedCode", "src/SumFixedCode.antt", "mended"),
                      ("largest.rt", "largestFixedCode", "src/LargestFixedCode.antt", "mended"),
                      ("sum.rt", "sumCode", "src/SumCode.antt", "faulty"), ("largest.rt", "largestCode", "src/LargestCode.antt", "faulty")],
    "arm64-macos": [("main.rt", "macMain", "src/Main42Mac.antt", "mended")],
}
LIBS = ["core", "os", "access", "global", "alloc", "heap", "std"]
DEPS = {"core": [], "os": ["core"], "global": ["core"], "access": ["core", "os"], "alloc": ["core", "global"],
        "heap": ["core", "os", "access", "alloc"], "std": ["core", "os", "access", "heap", "global", "alloc"]}


def build(rattle, library, source, target, out):
    args = [rattle, "build", "--unproved", "--target", target, "--baseline", "--crate-name", "app", "--output", out, "--library-crates", ",".join(LIBS)]
    args += [f"{lib}={library}/{lib}/src/lib.rt" + "".join("," + d for d in DEPS[lib]) for lib in LIBS]
    args.append(f"app={source},core,os,std")
    return subprocess.run(args, capture_output=True, text=True)


def main(argv):
    rattle = os.environ.get("RATTLE")
    if not rattle:
        print("skipped: set RATTLE to a compiler with the ARM64 backend")
        return 0
    library = os.environ.get("LIBRARY", os.path.join(ROOT, "rattle", "library"))
    targets = [argv[1]] if len(argv) == 2 and argv[0] == "--target" else list(CASES)
    status = 0
    with tempfile.TemporaryDirectory() as tmp:
        for target in targets:
            for source, name, module, which in CASES[target]:
                out = os.path.join(tmp, f"{name}-{target}")
                comp = rattle if which == "mended" else os.environ.get("RATTLE_FAULTY")
                if not comp:
                    print(f"skipped {source} ({module}): the faulty bytes need RATTLE_FAULTY, a compiler from before the mend")
                    continue
                done = build(comp, library, os.path.join(HERE, "..", "programs", "main42", source), target, out)
                if "built without the ARM64 backend" in done.stdout + done.stderr:
                    print(f"skipped {source} for {target}: this compiler has the stand-in, not the ARM64 backend")
                    continue
                if done.returncode != 0:
                    print(f"FAIL {source} for {target}: the build failed\n{done.stderr[-500:]}")
                    status = 1
                    continue
                check = subprocess.run([sys.executable, "-I", os.path.join(HERE, "extract_program.py"), "check-words", out, name,
                                        os.path.join(HERE, "..", module)], capture_output=True, text=True)
                print(f"{'ok  ' if check.returncode == 0 else 'FAIL'} {source} for {target}: {(check.stdout + check.stderr).strip().splitlines()[-1]}")
                status |= check.returncode != 0
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
