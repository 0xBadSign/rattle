# The linked Darwin write stub

[Issue #459](https://github.com/rattle-foundation/rattle/issues/459) asks how a caller can rely on a macOS library call.
Start with `Darwin.Write.stage_write` and `LoadedStage` in [Stage.lean](Darwin/Write/Stage.lean).
Run `lake build` in `arm64-model`. The default build includes the examples and the axiom check.

## What the caller gets

1. [Entry](Darwin/Write/Entry.lean) proves that eleven instructions reach the target in the write slot. The descriptor and buffer pointer arrive unchanged. X2 is the smaller of the requested count and `0x7ffff000`. The stub reserves 16 bytes for X29 and X30.
2. [Success](Darwin/Write/Success.lean) proves that a returning success takes four more instructions. For every permitted success reply, the proof derives that the list of output buffers is empty. X0 contains the count, which can be zero or smaller than requested.
3. [Failure](Darwin/Write/Failure.lean) proves that a returning error takes seven instructions to reach the errno accessor slot. After that call returns, the stub reads four bytes. For Darwin errno 1 through 107 it returns the negative of the corresponding table byte in ten instructions. Above 107 it skips the lookup and returns the original errno negated in six instructions.
4. Both cases restore SP, X29 and X30 and return to the original X30. The counts exclude the library bodies.

[Examples](Darwin/Write/Examples.lean) constructs two executions with synthetic call targets. One returns three bytes for a ten-byte request. The other turns Darwin errno 60 into −110. The example stack allowance of 4096 bytes is a model input. No measurement establishes a sufficient allowance.

## Assumptions

The theorem uses the [write contract](CLAIM.md) for a returning call. It assumes aligned SP and a nonwrapping stack window. The register values are parameters. Lean checks the alignment and arithmetic requirements. Real mapping, permissions and buffer validity are caller obligations.

`LoadedStage` assumes the extracted bytes are present in both instruction and data memory, with clearance below the stack. Library-private memory must exclude the saved pair, the translation table and the accessor slot. The proof derives the preservation it needs across the write. The two branch destinations are slot contents. Identifying them with the right library functions depends on X27 and dynamic linking.

The second call has a separate assumption, `ErrorReturn`. It must return the pointer to the four-byte errno cell, preserve its value, preserve SP, code and the frame, and resume at the saved link address. The caller theorem separately requires that the accessor preserve the translation table. The cell must fit without address wrap. The table specifies a byte translation. Its agreement with every Linux error convention is a separate question.

The stage-a fixture uses `Shape.compact`, with the restore pair at offset
212. The separate [file-sum build](https://github.com/rattle-foundation/rattle/pull/858#issuecomment-8140112243)
uses `Shape.wide` at its two write sites, with the restore pair at offset
332. Only the compact layout is covered by `stage_write`.

## Reproducing the fixture

The [stage-a artifact](https://github.com/rattle-foundation/rattle/actions/runs/52203401828) at commit `8cc538d14bfc59c5025af548e5267cbf1f12fade` contains two copies of the same 220-byte stub. The preferred addresses are `0x1000b46b4` and `0x1000f9f20`. With the extracted executable in the current directory, compare it to the fixture from `arm64-model/darwin` using Python 3.

```python
from hashlib import sha256
from pathlib import Path

image = Path("rattle").read_bytes()
assert sha256(image).hexdigest() == "0ed91e370aab1cae09774f27a8dbc8db6ccfc3412e4aacaa99b9107523b0379f"
source = Path("Darwin/Write/Stage.lean").read_text()
values = source.split("def stageBytes : List (BitVec 8) := [", 1)[1].split("]", 1)[0]
fixture = bytes(int(v) for v in values.split(","))
assert len(fixture) == 220
for offset in (0xb46b4, 0xf9f20):
    assert image[offset:offset + 220] == fixture
```

The independent reference is the `LINUX_ERRORS` literal in [ethaenall's reader](https://github.com/rattle-foundation/rattle/blob/5dcec99d13d120b6e7ddcb4f6737576e8f47418e/arm64-model/oracle/map_errno.py) from #842. Lean compares the fixture with the encoded instructions and the entire reference. Changing just byte 152 from 110 to 109 must fail both `image_match` and `word_match`. The extraction and symbol bindings are external checks. The theorem does not quantify over other compiler builds.
