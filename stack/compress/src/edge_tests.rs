//! The parts of RFC 1951, RFC 1952 and RFC 1950 that `tests.rs` leaves to one
//! side: streams written bit by bit in the test from the RFC's own tables,
//! the check values worked out by hand, the layout of a gzip member and a
//! zlib stream, and every way a stream can be refused.

use crate::{adler32, crc32, deflate, gunzip, gzip, inflate, unzlib, zlib, Error};

/// The bytes of a stream of these bits, each a value and how many of its low
/// bits count. RFC 1951 section 3.1.1 fills each byte from its least
/// significant end, so a value is written with its lowest bit first.
fn wire(bits: impl IntoIterator<Item = (u32, u32)>) -> Vec<u8> {
    let (mut held, mut count, mut out) = (0u32, 0, Vec::new());
    for (value, more) in bits {
        held |= value << count;
        count += more;
        while count >= 8 {
            out.push(held as u8);
            held >>= 8;
            count -= 8;
        }
    }
    if count > 0 {
        out.push(held as u8);
    }
    out
}

/// A Huffman code as RFC 1951 sends it: from its most significant bit, so its
/// bits are written the other way round from the rest.
fn code(bits: u32, len: u32) -> (u32, u32) {
    (bits.reverse_bits() >> (32 - len), len)
}

/// BFINAL = 1, then BTYPE = 01: one last block, with the fixed codes
/// (RFC 1951 section 3.2.6).
fn fixed() -> Vec<(u32, u32)> {
    vec![(1, 1), (1, 2)]
}

#[test]
fn a_crc32_taken_in_parts_is_the_crc32_of_the_whole() {
    // RFC 1952 section 8: the CRC of a stream is the CRC of its bytes run
    // together, so any split of the bytes gives the same value.
    for data in [&b"123456789"[..], b"a", b"ab", b"abcdefghijklmnop", b"The quick brown fox jumps over the lazy dog"] {
        let whole = crc32(data);
        for split in 0..=data.len() {
            let (first, second) = data.split_at(split);
            assert_eq!(crate::crc32::update(crc32(first), second), whole, "split at {split} of {:?}", data.len());
        }
    }
    // The empty part changes nothing, and nothing has the CRC zero.
    assert_eq!(crc32(b""), 0);
    assert_eq!(crate::crc32::update(0, b""), 0);
    let crc = crc32(b"hello");
    assert_eq!(crate::crc32::update(crc, b""), crc);
    // The check value of the standard, which every CRC-32 gives.
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn an_adler32_is_the_two_sums_the_rfc_names() {
    // RFC 1950 section 8: `a` starts at 1 and `b` at 0, each byte adds to
    // `a`, and `a` adds to `b`, both modulo 65521 (0xFFF1).
    assert_eq!(adler32(b""), 1);
    // a = 1 + 0x61 = 0x62, b = 0x62.
    assert_eq!(adler32(b"a"), 0x0062_0062);
    // a = 1 + 97 + 98 + 99 = 0x127, b = 98 + 196 + 295 = 0x24D.
    assert_eq!(adler32(b"abc"), 0x024D_0127);
    // a = 1 + 255 = 256 = 0x100, b = 0x100.
    assert_eq!(adler32(b"\xff"), 0x0100_0100);
    // a = 0x1FF, b = 0x100 + 0x1FF = 0x2FF.
    assert_eq!(adler32(b"\xff\xff"), 0x02FF_01FF);
    // The same sums written out longhand.
    let data = b"the rain in spain, and the rain again";
    let (mut a, mut b) = (1u64, 0u64);
    for &byte in &data[..] {
        a = (a + byte as u64) % 65_521;
        b = (b + a) % 65_521;
    }
    assert_eq!(adler32(data) as u64, (b << 16) | a);
}

#[test]
fn the_sums_are_reduced_at_the_end_of_each_run() {
    // zlib reduces the two sums every 5552 bytes, before either can pass
    // 2^32 (RFC 1950 section 9). The result is the plain modulo's, at the
    // edges of a run too.
    for len in [5_551, 5_552, 5_553, 11_104, 11_105, 20_000] {
        let data = vec![0xFFu8; len];
        let (mut a, mut b) = (1u64, 0u64);
        for &byte in &data {
            a = (a + byte as u64) % 65_521;
            b = (b + a) % 65_521;
        }
        assert_eq!(adler32(&data) as u64, (b << 16) | a, "{len} bytes");
    }
    // Two parts give the whole, wherever the cut is.
    let data = vec![0x7Fu8; 6_000];
    for cut in [0, 1, 5_551, 5_552, 5_999, 6_000] {
        let (first, second) = data.split_at(cut);
        assert_eq!(crate::zlib::update(crate::zlib::update(1, first), second), adler32(&data), "cut at {cut}");
    }
}

#[test]
fn stored_blocks_are_read_one_after_another() {
    // RFC 1951 section 3.2.4: BFINAL, the two bits 00, the rest of the byte
    // as padding, a length and its complement, then the bytes themselves.
    let stream = [
        0x00, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i', // not the last block: "hi"
        0x01, 0x01, 0x00, 0xFE, 0xFF, b'!', // the last one: "!"
    ];
    assert_eq!(inflate(&stream, 10).as_deref(), Ok(&b"hi!"[..]));
    // The limit covers both blocks together.
    assert_eq!(inflate(&stream, 2), Err(Error::TooLarge));
    // A length whose complement is not its own is refused.
    assert_eq!(inflate(&[0x01, 0x02, 0x00, 0xFE, 0xFF, b'h', b'i'], 10), Err(Error::Invalid));
    // A block whose bytes are not all there is truncated, never short.
    for cut in 0..stream.len() {
        assert_eq!(inflate(&stream[..cut], 10), Err(Error::Truncated), "cut at {cut}");
    }
}

#[test]
fn a_fixed_block_reads_a_literal_at_eight_bits_from_0x30() {
    // RFC 1951 section 3.2.6: the literals 0..=143 are the eight-bit codes
    // 0x30 to 0xBF, and 256, the end of the block, is seven bits of zeros.
    let mut bits = fixed();
    bits.push(code(0x71, 8)); // 'A' is 0x41, so 0x30 + 0x41
    bits.push(code(0, 7)); // the end of the block
    let stream = wire(bits);
    assert_eq!(inflate(&stream, 1).as_deref(), Ok(&b"A"[..]));
    // Not one byte more may be written.
    assert_eq!(inflate(&stream, 0), Err(Error::TooLarge));
    // The literals 144..=255 are nine bits, from 0x190.
    let mut bits = fixed();
    bits.push(code(0x190, 9)); // the literal 144, which is the byte 0x90
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 1).as_deref(), Ok(&b"\x90"[..]));
}

#[test]
fn a_repeat_copies_what_is_behind_it_and_may_run_past_its_own_start() {
    // A length of 3 at a distance of 1 writes the byte three more times,
    // RFC 1951 section 3.2.3.
    let mut bits = fixed();
    bits.push(code(0x91, 8)); // 'a' is 0x61
    bits.push(code(1, 7)); // the length code 257: three bytes, no extra bits
    bits.push(code(0, 5)); // the distance code 0: one byte back
    bits.push(code(0, 7));
    let stream = wire(bits);
    assert_eq!(inflate(&stream, 4).as_deref(), Ok(&b"aaaa"[..]));
    assert_eq!(inflate(&stream, 3), Err(Error::TooLarge));

    // Six bytes at a distance of four: each round copies all there is from
    // the start of the match, which doubles.
    let mut bits = fixed();
    for literal in [0x91u32, 0x92, 0x93, 0x94] {
        bits.push(code(literal, 8)); // "abcd"
    }
    bits.push(code(4, 7)); // the length code 260: six bytes
    bits.push(code(3, 5)); // the distance code 3: four bytes back
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 10).as_deref(), Ok(&b"abcdabcdab"[..]));
}

#[test]
fn a_code_outside_the_tables_and_a_distance_before_the_start_are_refused() {
    // 286 and 287 are no length code, and 30 and 31 are no distance code.
    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(0xC6, 8)); // the symbol 286, which is 0xC0 + 6
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 4), Err(Error::Invalid));

    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(1, 7));
    bits.push(code(30, 5)); // the distance code 30, which has no base
    bits.push(code(0, 7));
    // More bytes, or the decoder runs out while it looks for a longer code.
    bits.push((0, 16));
    assert_eq!(inflate(&wire(bits), 4), Err(Error::Invalid));

    // Two bytes back with one byte written is no repeat at all.
    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(1, 7));
    bits.push(code(1, 5)); // the distance code 1: two bytes back
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 4), Err(Error::Distance));
}

#[test]
fn a_stored_block_and_a_fixed_one_are_read_in_one_stream() {
    // A stored block ends at the byte after its bytes (RFC 1951 section
    // 3.2.4), so the fixed block after it starts at a byte's edge.
    let mut bits: Vec<(u32, u32)> = vec![(0, 1), (0, 2), (0, 5)]; // not the last block, stored, padding
    bits.push((0x0002, 16)); // the length, little endian
    bits.push((0xFFFD, 16)); // its complement
    bits.push((u32::from(b'h'), 8));
    bits.push((u32::from(b'i'), 8));
    bits.extend(fixed());
    bits.push(code(0x71, 8)); // 'A'
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 3).as_deref(), Ok(&b"hiA"[..]));
}

#[test]
fn a_dynamic_block_that_names_more_codes_than_there_are_is_refused() {
    // RFC 1951 section 3.2.7: HLIT is five bits more than 256 and at most
    // 286 literal/length codes; HDIST is five bits more than one and at most
    // 30 distance codes.
    let mut bits: Vec<(u32, u32)> = vec![(1, 1), (2, 2)]; // the last block, the dynamic codes
    bits.extend([(30, 5), (0, 5), (0, 4)]);
    assert_eq!(inflate(&wire(bits), 10), Err(Error::Invalid));
    let mut bits: Vec<(u32, u32)> = vec![(1, 1), (2, 2)];
    bits.extend([(0, 5), (30, 5), (0, 4)]);
    assert_eq!(inflate(&wire(bits), 10), Err(Error::Invalid));
}

#[test]
fn a_stream_cut_anywhere_is_truncated_and_one_with_a_byte_after_it_is_trailing() {
    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(0, 7));
    let stream = wire(bits);
    assert_eq!(inflate(&stream, 1).as_deref(), Ok(&b"a"[..]));
    for cut in 0..stream.len() {
        assert_eq!(inflate(&stream[..cut], 10), Err(Error::Truncated), "cut at {cut}");
    }
    let mut extra = stream.clone();
    extra.push(0);
    assert_eq!(inflate(&extra, 10), Err(Error::Trailing));
    // The empty input is the fixed block that ends at once, and it may write
    // nothing at all.
    assert_eq!(deflate(b""), vec![0x03, 0x00]);
    assert_eq!(inflate(&[0x03, 0x00], 0).as_deref(), Ok(&b""[..]));
}

#[test]
fn a_gzip_member_is_a_header_a_deflate_stream_and_its_crc_and_length() {
    // RFC 1952 section 2.3: the magic, the method 8, no flags, no time, and
    // the operating system "unknown", so the same input gives the same
    // bytes; then the CRC-32 and the length, both little endian.
    assert_eq!(gzip(b""), vec![0x1F, 0x8B, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]);
    for data in [&b""[..], b"a", b"hello hello hello", b"the quick brown fox jumps over the lazy dog"] {
        let member = gzip(data);
        assert_eq!(&member[..10], &[0x1F, 0x8B, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF], "{:?}", data.len());
        assert_eq!(&member[10..member.len() - 8], &deflate(data)[..], "{:?}", data.len());
        assert_eq!(&member[member.len() - 8..member.len() - 4], &crc32(data).to_le_bytes()[..], "{:?}", data.len());
        assert_eq!(&member[member.len() - 4..], &(data.len() as u32).to_le_bytes()[..], "{:?}", data.len());
        assert_eq!(gunzip(&member, data.len()).as_deref(), Ok(data), "{:?}", data.len());
        // The same bytes every time: nothing of the clock or the system.
        assert_eq!(gzip(data), member);
    }
}

#[test]
fn a_gzip_header_that_is_not_one_is_refused() {
    let member = gzip(b"data");
    assert_eq!(gunzip(&[], 10), Err(Error::Truncated));
    // Fewer than ten bytes is not a header.
    for cut in 0..10 {
        assert_eq!(gunzip(&member[..cut], 100), Err(Error::Truncated), "cut at {cut}");
    }
    // The magic, and the method: only DEFLATE, and nothing else.
    for (at, byte) in [(0, 0x1E), (0, 0x00), (1, 0x8A), (2, 7), (2, 0)] {
        let mut bad = member.clone();
        bad[at] = byte;
        assert_eq!(gunzip(&bad, 100), Err(Error::Header), "byte {at} = {byte:#04x}");
    }
    // The three bits that are reserved must be clear.
    for flag in [0x20, 0x40, 0x80, 0xE0] {
        let mut bad = member.clone();
        bad[3] = flag;
        assert_eq!(gunzip(&bad, 100), Err(Error::Header), "flag {flag:#04x}");
    }
    // A name or a comment that never ends, and an extra field longer than
    // what is there, are truncated.
    for flags in [0x08u8, 0x10] {
        let mut bad = member[..10].to_vec();
        bad[3] = flags;
        bad.extend_from_slice(b"no end");
        assert_eq!(gunzip(&bad, 100), Err(Error::Truncated), "flags {flags:#04x}");
    }
    let mut extra = member[..10].to_vec();
    extra[3] = 0x04;
    extra.extend_from_slice(&[0xFF, 0x00]); // an extra field of 255 bytes, of which there are none
    assert_eq!(gunzip(&extra, 100), Err(Error::Truncated));
}

#[test]
fn a_gzip_member_cut_anywhere_loses_its_end_and_is_refused() {
    let member = gzip(b"some text, some text");
    assert!(member.len() > 18);
    for cut in 0..member.len() {
        assert_eq!(gunzip(&member[..cut], 1_000), Err(Error::Truncated), "cut at {cut}");
    }
    assert_eq!(gunzip(&member, 1_000).as_deref(), Ok(&b"some text, some text"[..]));
    // The limit is the length of all the members' outputs together, and an
    // empty member needs none of it.
    assert_eq!(gunzip(&gzip(b""), 0).as_deref(), Ok(&b""[..]));
    assert_eq!(gunzip(&gzip(b"a"), 0), Err(Error::TooLarge));
    assert_eq!(gunzip(&gzip(b"a"), 1).as_deref(), Ok(&b"a"[..]));
}

#[test]
fn a_wrong_checksum_at_the_end_of_a_stream_is_refused() {
    // RFC 1952 section 2.3 and RFC 1950 section 2.2: the CRC-32 and the
    // length of a gzip member, and the Adler-32 of a zlib stream, are what
    // says the bytes arrived as they were sent.
    let member = gzip(b"checked");
    let n = member.len();
    for at in [n - 8, n - 5, n - 1] {
        let mut bad = member.clone();
        bad[at] ^= 0x01;
        assert_eq!(gunzip(&bad, 100), Err(Error::Check), "byte {at}");
    }
    let stream = zlib(b"checked");
    let n = stream.len();
    for at in [n - 4, n - 1] {
        let mut bad = stream.clone();
        bad[at] ^= 0x01;
        assert_eq!(unzlib(&bad, 100), Err(Error::Check), "byte {at}");
    }
}

#[test]
fn a_zlib_stream_is_its_header_a_deflate_stream_and_its_adler32() {
    // RFC 1950 section 2.2: 0x78 0x9C is method 8 with a 32 KiB window and
    // the two check bits that make the pair a multiple of 31; the Adler-32
    // that ends the stream is big endian.
    assert_eq!(zlib(b""), vec![0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]);
    for data in [&b""[..], b"a", b"hello hello hello", &[0xFFu8; 300][..]] {
        let stream = zlib(data);
        assert_eq!(&stream[..2], &[0x78, 0x9C], "{:?}", data.len());
        assert_eq!(&stream[2..stream.len() - 4], &deflate(data)[..], "{:?}", data.len());
        assert_eq!(&stream[stream.len() - 4..], &adler32(data).to_be_bytes()[..], "{:?}", data.len());
        assert_eq!(unzlib(&stream, data.len()).as_deref(), Ok(data), "{:?}", data.len());
        assert_eq!(zlib(data), stream);
    }
}

#[test]
fn a_zlib_header_this_crate_cannot_read_is_refused() {
    let stream = zlib(b"hello");
    // Fewer than two bytes is no header at all.
    assert_eq!(unzlib(&[], 10), Err(Error::Truncated));
    assert_eq!(unzlib(&stream[..1], 10), Err(Error::Truncated));
    // Another method, another window, wrong check bits, and a preset
    // dictionary, which nothing here has to give.
    for head in [[0x77, 0x9C], [0x88, 0x98], [0x88, 0x99], [0x78, 0x9D], [0x78, 0xBB]] {
        let mut bad = stream.clone();
        bad[..2].copy_from_slice(&head);
        assert_eq!(unzlib(&bad, 10), Err(Error::Header), "{head:02x?}");
    }
    // A cut stream is truncated, and a byte after it is trailing.
    for cut in 0..stream.len() {
        assert_eq!(unzlib(&stream[..cut], 10), Err(Error::Truncated), "cut at {cut}");
    }
    let mut trailing = stream.clone();
    trailing.push(0);
    assert_eq!(unzlib(&trailing, 10), Err(Error::Trailing));
    // The limit on the output is the caller's, and it is exact.
    assert_eq!(unzlib(&stream, 5).as_deref(), Ok(&b"hello"[..]));
    assert_eq!(unzlib(&stream, 4), Err(Error::TooLarge));
}

/// Bytes that look like nothing: a linear congruential generator, as in
/// `tests.rs`.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..len)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (x >> 16) as u8
        })
        .collect()
}

#[test]
fn the_encoder_writes_the_shortest_form_it_knows() {
    // A one-byte input is one literal and the end of the block: three bytes,
    // a fixed block, which is shorter than the six a stored block needs.
    let one = deflate(b"A");
    assert_eq!(one.len(), 3);
    assert_eq!(one[0] & 0b111, 0b011, "BFINAL then BTYPE 01: the fixed codes");
    assert_eq!(inflate(&one, 1).as_deref(), Ok(&b"A"[..]));
    // An input that does not compress is stored, five bytes for each block:
    // the fixed codes would spend more than eight bits on half the bytes.
    let random = noise(10_000, 5);
    let packed = deflate(&random);
    assert_eq!(packed.len(), random.len() + 5);
    assert_eq!(packed[0] & 0b111, 0b001, "BFINAL, then BTYPE 00: one stored block");
    assert_eq!(inflate(&packed, random.len()).as_deref(), Ok(&random[..]));
    // The limit is exact for a decompressor that reads the same bytes.
    assert_eq!(inflate(&packed, random.len() - 1), Err(Error::TooLarge));
}

#[test]
fn every_kind_of_refusal_has_a_stream_that_shows_it() {
    // The seven errors of this crate, each from a stream whose bytes are
    // written here.
    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(0, 7));
    let stream = wire(bits);
    assert_eq!(inflate(&stream[..1], 10), Err(Error::Truncated));
    assert_eq!(inflate(&[0x07], 10), Err(Error::Invalid));
    assert_eq!(inflate(&stream, 0), Err(Error::TooLarge));
    let mut trailing = stream.clone();
    trailing.push(0);
    assert_eq!(inflate(&trailing, 10), Err(Error::Trailing));
    let mut bits = fixed();
    bits.push(code(0x91, 8));
    bits.push(code(1, 7));
    bits.push(code(1, 5));
    bits.push(code(0, 7));
    assert_eq!(inflate(&wire(bits), 10), Err(Error::Distance));
    // A gzip member whose method is not DEFLATE, and one whose length field
    // is not the length of what was read.
    assert_eq!(gunzip(&[0x1F, 0x8B, 0x07, 0, 0, 0, 0, 0, 0, 0xFF], 10), Err(Error::Header));
    let mut bad = gzip(b"x");
    let n = bad.len();
    bad[n - 1] ^= 0x01;
    assert_eq!(gunzip(&bad, 10), Err(Error::Check));
}
