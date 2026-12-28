# SPDX-License-Identifier: Apache-2.0
"""Observe the entry state of a native Apple silicon process before its first frame."""
import platform
import struct
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
# The stage-a compiler and the two-byte sum example have different entry offsets.
WORDS = {
    0x9005C: (0x1000001B, 0xD2800B89, 0xF2A00129, 0xCB09037B, 0xAA0103F3, 0xAA0203F4),
    0xC314: (0x1000001B, 0xD2986289, 0xF2A00009, 0xCB09037B, 0xAA0103F3, 0xAA0203F4),
}


def check_image(image, offset, stack):
    magic, cpu, _, kind, count, size, _, _ = struct.unpack_from("<8I", image)
    if (magic, cpu, kind) != (0xFEEDFACF, 0x100000C, 2):
        raise ValueError("expected a thin arm64 Mach-O executable")
    pos = 32
    entries = []
    for _ in range(count):
        cmd, length = struct.unpack_from("<II", image, pos)
        if length < 8 or pos + length > 32 + size:
            raise ValueError("bad load command")
        if cmd == 0x80000028:
            if length != 24:
                raise ValueError("bad LC_MAIN")
            entries.append(struct.unpack_from("<QQ", image, pos + 8))
        pos += length
    if pos != 32 + size or len(entries) != 1:
        raise ValueError("expected one LC_MAIN")
    entry, requested = entries[0]
    # The probe saves SP and three registers before executing the six words.
    if requested != stack or struct.unpack_from("<6I", image, entry + 16) != WORDS[offset]:
        raise ValueError("unexpected stack request or entry instructions")


def run(directory, offset, stack):
    exe = directory / f"entry-{offset}-{stack}"
    flags = ["-Wl,-stack_size,0x2000000"] if stack else []
    subprocess.run(["cc", "-arch", "arm64", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                    f"-DENTRY_OFFSET={offset}", HERE / "main.S", HERE / "inspect.c",
                    "-o", exe, *flags], check=True)
    subprocess.run(["codesign", "--verify", "--strict", exe], check=True)
    check_image(exe.read_bytes(), offset, stack)
    print(f"entry offset {offset:#x}, stack request {stack}")
    for args in ([], ["", "two words", "π"]):
        for env in ({}, {"FIRST": "one", "SECOND": ""}):
            result = subprocess.run([exe, *args], env=env, text=True, capture_output=True,
                                    check=True, timeout=10)
            expected = f"argc={1 + len(args)} env={len(env)} aligned=1 vectors=1 prefix=1 "
            if not result.stdout.startswith(expected):
                raise ValueError(result.stdout)
            print(result.stdout.strip())


if __name__ == "__main__":
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise SystemExit("run on Apple silicon with native Python and Xcode command line tools")
    with tempfile.TemporaryDirectory() as tmp:
        for entry_offset in WORDS:
            for requested_stack in (0, 32 << 20):
                run(Path(tmp), entry_offset, requested_stack)
