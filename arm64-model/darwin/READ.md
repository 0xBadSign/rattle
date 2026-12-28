# Returning reads on Apple silicon macOS

The trusted row is `ssize_t read(int fd, void *buf, size_t nbyte)`, imported as
`_read`. X1 points to the destination and X2 holds its capacity. This contract
describes one call that returns. It gives no progress guarantee and makes no
claim about the file position or which file supplied the bytes.

## What the caller assumes

Use the single-threaded, uninterposed process and stack, library memory and
errno assumptions of [CLAIM.md](CLAIM.md), applied to the returning read.
In addition to the alignment and stack obligations in `Requires`, the caller
supplies a writable destination of the requested size, disjoint from code,
library-private memory and the callee's stack window. Its end must be at most
2^64 in natural-number arithmetic. Mapping and writability are external
assumptions. `read_prefix` takes the arithmetic bound explicitly.

Assume the call satisfies `CallContract` for some reply. It may change the
whole requested buffer on either return path. Only the prefix of a successful
read is specified. The unwritten suffix cannot be used as evidence that any
bytes there stayed unchanged. On error, X0 is all ones and the modeled errno
cell holds the positive error number.

## What Lean derives

`read_success` gives a single payload of exactly the returned count, bounded
by the requested capacity and representable as a nonnegative signed 64-bit
result. Each payload byte must be present in the returned memory.
`read_prefix` connects these bytes to A64 byte loads. A zero return supplies
one empty payload. It can also occur for a zero-size request. The contract
does not infer end of file. The write-specific INT_MAX assumption is absent.

`read_outside` applies on success and failure. `read_canary` specializes it
to the first address beyond the request. `short_read` constructs a one-byte
success for a four-byte request. `wrong_length`, `wrong_byte` and
`excess_count` reject inconsistent replies. These are properties of the
contract. They do not verify libSystem itself.

## Reproduce the observations

From this directory on a Mac, run the following in a shell.

```sh
tmp=$(mktemp -d)
cc -arch arm64 -std=c11 -O2 -Wall -Wextra -Werror probes/probe_read.c -o "$tmp/probe"
"$tmp/probe"
```

The six cases on the M5 Pro covered an empty nonblocking pipe, a zero-size
request, a three-byte read containing an embedded zero, a full eight-byte
read, end of stream and an invalid descriptor. Both outer canaries survived.
These observations concern the supplied pipe and invalid-descriptor cases.
