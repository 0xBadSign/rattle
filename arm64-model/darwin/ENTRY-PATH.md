# From the entry prefix to main

`Darwin.EntryPath.sound` proves what follows when `enter` accepts a
starting state. It joins the first six instructions to the rest of the
run up to the first library request. On these two images that span includes relocation and
the two vector walks. The theorem checks endpoints and requests. It
does not count loop visits or rule out an earlier visit to main. The checker requires a request for a 44-byte anonymous
mapping. After a scripted success it runs 69 instructions to the request
to ignore SIGPIPE. With a second scripted success, eight more steps reach
the first word of main. The checker stops before executing that word.

| Image | Entry offset | Steps to mmap | Main offset | Link at main |
| --- | --- | --- | --- | --- |
| stage-a | 0x9005c | 22534 | 0x90000 | base + 0x9028c |
| file sum | 0xc314 | 124 | 0xc000 | base + 0xc544 |

The two layouts have 2496 and 6 relocation rows respectively. Each
additional row costs nine model steps. These counts are specific to this
example with argv containing only "sum" and an empty environment.

The checker requires the main PC, first instruction word, link, recovered
image base in X27, zero X26 and X29, and unchanged aligned SP with room
for the 30 MiB subtraction in X28. This last condition is arithmetic.
It does not establish that the stack memory is mapped. All 28 bytes
of the expected pointer and string data and all 48 bytes of the six
bounds must be present and equal to their expected values. A missing
zero byte fails these checks. They describe final memory, without a
claim that every byte was stored during the trace or that all other
memory was preserved.

`Darwin.EntryPath.replay_sound` ties that trace to the supplied byte array.
It starts the model from that array and requires all four little-endian
bytes of the first instruction of main at the selected file offset.
This check uses fixed offsets and assumes the mapping described below.

For the file sum, `from_main` joins this result to the startup path
in `Darwin.Stream.Evidence` for the same bytes. The first eight of the
3038 steps after the signal reply reach main. The remaining 3030 start
from that exact state and reach the next mapping request. The rest of
the path reaches the same read request. This requires both results.
Reaching main alone gives no guarantee that the read will happen.

## Reproduce

Use the [stage-a compiler](https://github.com/rattle-foundation/rattle/actions/runs/52203401828)
from the entry probe and the addition image from [the file sum](FILE-SUM.md).
From `arm64-model`, with Lean 4.33.1, run

```sh
python3 darwin/probes/entry/probe.py --match stage833.bin good.bin
lake build
lake env lean --run darwin/probes/entry_path.lean stage833.bin good.bin
```

The Python command checks the hashes and entry words. The Lean probe
checks sizes and reads both files as data. It checks the endpoint and
removes each of the 76 output bytes separately to test the byte checker.
For each image the probe checks four truncations of the destination
word with the byte checker and flips a bit in each byte separately
through the replay interface. It also alters six instruction words in
separate copies of the file sum
and requires each replay to fail.

## Scope

The probe uses a synthetic initial state, a fixed image base of
0x100000000 and fixed fetch windows. The compiler window runs
from main through the exit tail. The file sum reuses the full window
from `Darwin.Stream.init` (offsets 0xc000 through 0x2bfff). Data
memory is separate. Imported addresses are raw file tokens. The
checker assumes the mappings, permissions and simulated register
effects. The model can read absent bytes as zero outside explicit
presence checks. It does not prove that every relocation is correct,
that the loader or libSystem implements the model, or that other
arguments, layouts, library replies or startup failures are covered.
Acceptance of these images is tested by evaluation. The theorem is a
conditional statement about accepted runs, with no source-level claim.
