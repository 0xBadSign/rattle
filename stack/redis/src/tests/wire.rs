//! The wire protocol on bytes, with no socket: the reply parser of RESP2 and RESP3 with its limits, the errors it
//! names, the writer of a command, and what a value gives the caller.
//!
//! Every expected value below is worked out by hand from the protocol (RESP2 as the Redis protocol manual writes it,
//! RESP3 in its specification) and from the doc comments of `resp.rs`, `error.rs` and `collections.rs`; each test
//! names the rule it pins in a comment. The pure helpers of `tests.rs` (`simple`, `err`, `integer`, `bulk`, `array`,
//! `parse_all`, `parse_byte_by_byte`) come in through `use super::*`.

use super::*;

// ---- helpers ----

/// Feeds `bytes` in two pieces, cut at `at`, and gives every value it read.
fn parse_in_two(bytes: &[u8], at: usize, limits: Limits) -> Result<Vec<Value>, Error> {
    let mut parser = Parser::new(limits);
    let mut values = Vec::new();
    for piece in [&bytes[..at], &bytes[at..]] {
        parser.feed(piece);
        while let Some(value) = parser.next_value()? {
            values.push(value);
        }
    }
    Ok(values)
}

/// Feeds `bytes` in three pieces, cut at `first` and `second`, and gives every value it read.
fn parse_in_three(bytes: &[u8], first: usize, second: usize, limits: Limits) -> Result<Vec<Value>, Error> {
    let mut parser = Parser::new(limits);
    let mut values = Vec::new();
    for piece in [&bytes[..first], &bytes[first..second], &bytes[second..]] {
        parser.feed(piece);
        while let Some(value) = parser.next_value()? {
            values.push(value);
        }
    }
    Ok(values)
}

/// `depth` arrays one inside the other, with an integer at the bottom: the integer is at depth `depth`.
fn nested_integers(depth: usize) -> Vec<u8> {
    let mut bytes = "*1\r\n".repeat(depth).into_bytes();
    bytes.extend_from_slice(b":1\r\n");
    bytes
}

// ---- the types of RESP2 ----

#[test]
fn a_simple_string_arrives_without_its_terminator() {
    // A `+` then the text then CRLF: the CRLF is framing, and empty text is still a value.
    assert_eq!(parse_all(b"+OK\r\n+\r\n", Limits::default()).unwrap(), vec![Value::SimpleString("OK".to_string()), Value::SimpleString(String::new())]);
}

#[test]
fn an_error_reply_is_a_value_that_is_an_error() {
    // A `-` then the server's text: a whole reply, so the parser gives a value and the connection stays usable.
    let values = parse_all(b"-ERR unknown command 'foo'\r\n-\r\n", Limits::default()).unwrap();
    assert_eq!(values, vec![Value::Error("ERR unknown command 'foo'".to_string()), Value::Error(String::new())]);
    assert!(values[0].is_error() && values[1].is_error());
    assert!(!Value::SimpleString("OK".to_string()).is_error() && !Value::Integer(0).is_error());
}

#[test]
fn an_integer_reply_spans_the_whole_of_i64() {
    // A `:` then a decimal number: the sign is `-`, `+` or absent, and a minus in front of zero is still zero.
    let bytes = b":0\r\n:-0\r\n:+5\r\n:12345\r\n:-9223372036854775808\r\n:9223372036854775807\r\n";
    assert_eq!(parse_all(bytes, Limits::default()).unwrap(), [0, 0, 5, 12345, i64::MIN, i64::MAX].map(Value::Integer).to_vec());
    // The low end one byte at a time: its magnitude does not fit in a positive i64, so it is accumulated negatively.
    assert_eq!(parse_byte_by_byte(b":-9223372036854775808\r\n", Limits::default()).unwrap(), vec![Value::Integer(i64::MIN)]);
}

#[test]
fn a_bulk_string_carries_its_bytes_and_a_null_one_is_not_an_empty_one() {
    // A `$` then the length in bytes then CRLF then exactly that many bytes then CRLF: the length decides where the
    // body ends, so a CRLF or a `$` inside it can change nothing, and the length may carry a `+`.
    let cases: Vec<(Vec<u8>, Value)> = vec![
        (b"$5\r\nhello\r\n".to_vec(), Value::BulkString(Some(b"hello".to_vec()))),
        (b"$0\r\n\r\n".to_vec(), Value::BulkString(Some(Vec::new()))),
        (b"$3\r\na\r\n\r\n".to_vec(), Value::BulkString(Some(b"a\r\n".to_vec()))),
        (b"$2\r\n\xff\x00\r\n".to_vec(), Value::BulkString(Some(vec![0xff, 0x00]))),
        (b"$+5\r\nhello\r\n".to_vec(), Value::BulkString(Some(b"hello".to_vec()))),
        (b"$-1\r\n".to_vec(), Value::BulkString(None)),
    ];
    for (bytes, expected) in cases {
        assert_eq!(parse_all(&bytes, Limits::default()).unwrap(), vec![expected], "{bytes:?}");
    }
    // A null has no text; an empty string has the empty text.
    let null = parse_all(b"$-1\r\n", Limits::default()).unwrap();
    let empty = parse_all(b"$0\r\n\r\n", Limits::default()).unwrap();
    assert_eq!(null[0].as_str(), None);
    assert_eq!(empty[0].as_str(), Some(""));
}

#[test]
fn an_array_holds_its_values_in_their_order_and_may_be_null() {
    // `*` then the number of elements, then each element as a value of its own.
    assert_eq!(parse_all(b"*3\r\n:1\r\n$1\r\na\r\n+ok\r\n", Limits::default()).unwrap(), vec![Value::Array(Some(vec![Value::Integer(1), Value::BulkString(Some(b"a".to_vec())), Value::SimpleString("ok".to_string())]))]);
    // `*0` is an array of no element; `*-1` is the null array, which is not the empty one.
    assert_eq!(parse_all(b"*0\r\n", Limits::default()).unwrap(), vec![Value::Array(Some(Vec::new()))]);
    assert_eq!(parse_all(b"*-1\r\n", Limits::default()).unwrap(), vec![Value::Array(None)]);
}

// ---- the types of RESP3 ----

#[test]
fn a_null_a_boolean_and_a_double_are_values() {
    // `_`, `#t`, `#f`, and `,` then a decimal number, `inf`, `-inf` or `nan`.
    let values = parse_all(b"_\r\n#t\r\n#f\r\n,3.14\r\n,0\r\n,1e3\r\n,inf\r\n,-inf\r\n,nan\r\n", Limits::default()).unwrap();
    let plain = vec![Value::Null, Value::Boolean(true), Value::Boolean(false), Value::Double(3.14), Value::Double(0.0), Value::Double(1000.0)];
    assert_eq!(values[..6].to_vec(), plain);
    assert_eq!((values[6].clone(), values[7].clone()), (Value::Double(f64::INFINITY), Value::Double(f64::NEG_INFINITY)));
    assert!(matches!(values[8], Value::Double(n) if n.is_nan()), "{:?}", values[8]);
}

#[test]
fn a_big_number_keeps_its_digits() {
    // A `(` then a decimal number of any size, kept as its digits: nothing is lost to a type that cannot hold it.
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (b"(3492890652409043852930850943825024385\r\n".to_vec(), "3492890652409043852930850943825024385"),
        (b"(-12\r\n".to_vec(), "-12"),
        (b"(0\r\n".to_vec(), "0"),
    ];
    for (bytes, digits) in cases {
        assert_eq!(parse_all(&bytes, Limits::default()).unwrap(), vec![Value::BigNumber(digits.to_string())], "{bytes:?}");
    }
}

#[test]
fn a_verbatim_string_keeps_its_format() {
    // A `=` then the length, three letters, a `:` and the data; the value holds the format with the data.
    assert_eq!(parse_all(b"=15\r\ntxt:Some string\r\n", Limits::default()).unwrap(), vec![Value::VerbatimString(b"txt:Some string".to_vec())]);
    // The shortest: a format and no data, which is four bytes.
    assert_eq!(parse_all(b"=4\r\nmk:\r\n", Limits::default()).unwrap(), vec![Value::VerbatimString(b"mk:".to_vec())]);
}

#[test]
fn a_map_a_set_and_a_push_keep_their_elements_in_order() {
    // `%` then the entries as key and value, `~` then the members, `>` then the elements: each keeps what came.
    assert_eq!(parse_all(b"%2\r\n+first\r\n:1\r\n+second\r\n:2\r\n", Limits::default()).unwrap(), vec![Value::Map(vec![(Value::SimpleString("first".to_string()), Value::Integer(1)), (Value::SimpleString("second".to_string()), Value::Integer(2))])]);
    assert_eq!(parse_all(b"~3\r\n$1\r\nc\r\n$1\r\na\r\n$1\r\nb\r\n", Limits::default()).unwrap(), vec![Value::Set(vec![Value::BulkString(Some(b"c".to_vec())), Value::BulkString(Some(b"a".to_vec())), Value::BulkString(Some(b"b".to_vec()))])]);
    // The client drops a push while it waits for a reply, so it must never be taken for one: it has a type of its own.
    assert_eq!(parse_all(b">2\r\n+message\r\n:1\r\n", Limits::default()).unwrap(), vec![Value::Push(vec![Value::SimpleString("message".to_string()), Value::Integer(1)])]);
}

#[test]
fn a_blob_error_is_a_value_that_is_an_error() {
    // A `!` then the length then CRLF, the bytes, CRLF: twenty-one bytes of `SYNTAX invalid syntax`.
    let values = parse_all(b"!21\r\nSYNTAX invalid syntax\r\n", Limits::default()).unwrap();
    assert_eq!(values, vec![Value::BlobError(b"SYNTAX invalid syntax".to_vec())]);
    assert!(values[0].is_error());
}

#[test]
fn an_attribute_holds_its_pairs_and_the_reply_it_applies_to() {
    // A `|` then the number of pairs, the pairs, and the reply the metadata is about, which comes last.
    let two = Value::Attribute { attributes: vec![(Value::BulkString(Some(b"a".to_vec())), Value::Integer(1)), (Value::BulkString(Some(b"b".to_vec())), Value::Integer(2))], reply: Box::new(Value::SimpleString("OK".to_string())) };
    assert_eq!(parse_all(b"|2\r\n$1\r\na\r\n:1\r\n$1\r\nb\r\n:2\r\n+OK\r\n", Limits::default()).unwrap(), vec![two]);
    // No metadata at all: only the reply is left.
    assert_eq!(parse_all(b"|0\r\n:5\r\n", Limits::default()).unwrap(), vec![Value::Attribute { attributes: Vec::new(), reply: Box::new(Value::Integer(5)) }]);
}

#[test]
fn an_aggregate_with_no_element_is_empty_and_not_null() {
    // `%0`, `~0`, `>0` and `*0` are aggregates of no element; `*-1` is the only null one.
    assert_eq!(parse_all(b"%0\r\n~0\r\n>0\r\n*0\r\n", Limits::default()).unwrap(), vec![Value::Map(Vec::new()), Value::Set(Vec::new()), Value::Push(Vec::new()), Value::Array(Some(Vec::new()))]);
}

// ---- the shape of a reply ----

#[test]
fn aggregates_nest_to_any_arrangement() {
    // An array of an array and a map, and the map's value is itself an array.
    let expected = vec![Value::Array(Some(vec![Value::Array(Some(vec![Value::Integer(1)])), Value::Map(vec![(Value::SimpleString("key".to_string()), Value::Array(Some(vec![Value::BulkString(Some(b"v".to_vec()))])))])]))];
    assert_eq!(parse_all(b"*2\r\n*1\r\n:1\r\n%1\r\n+key\r\n*1\r\n$1\r\nv\r\n", Limits::default()).unwrap(), expected);
}

// ---- bytes in any split ----

#[test]
fn an_incomplete_reply_holds_its_bytes_until_the_rest_arrives() {
    // No bytes are no value, and nothing is held for them.
    let mut parser = Parser::new(Limits::default());
    assert_eq!((parser.next_value(), parser.has_pending()), (Ok(None), false));
    // A value comes only when its last byte is in, and its bytes wait until then.
    parser.feed(b"$5\r\nhel");
    assert_eq!((parser.next_value(), parser.has_pending()), (Ok(None), true));
    parser.feed(b"lo\r\n");
    assert_eq!(parser.next_value(), Ok(Some(Value::BulkString(Some(b"hello".to_vec())))));
    // A `\r` whose `\n` has not come is not yet the end of the line.
    let mut parser = Parser::new(Limits::default());
    parser.feed(b"+bad\r");
    assert_eq!(parser.next_value(), Ok(None));
    parser.feed(b"\n");
    assert_eq!(parser.next_value(), Ok(Some(Value::SimpleString("bad".to_string()))));
}

#[test]
fn two_replies_in_one_feed_come_out_in_order_and_nothing_is_held_after_the_last() {
    let mut parser = Parser::new(Limits::default());
    parser.feed(b"+PONG\r\n:1\r\n");
    assert_eq!(parser.next_value(), Ok(Some(Value::SimpleString("PONG".to_string()))));
    assert!(parser.has_pending());
    assert_eq!(parser.next_value(), Ok(Some(Value::Integer(1))));
    // The last byte has been used: the parser holds nothing, which is how a server knows a command ended.
    assert_eq!((parser.next_value(), parser.has_pending()), (Ok(None), false));
}

#[test]
fn every_reply_cut_at_every_position_gives_the_same_values() {
    // One value of every type, then a cut at every byte boundary of the whole.
    let bytes = [
        simple("OK"), err("ERR bad"), integer(i64::MIN), bulk(b"some value with \r\n inside"), null_bulk(),
        array(&[bulk(b"a"), array(&[integer(1), null_array()])]),
        b"%1\r\n+key\r\n:7\r\n".to_vec(), b"~1\r\n+one\r\n".to_vec(), b">1\r\n+push\r\n".to_vec(), b"_\r\n".to_vec(),
        b"#f\r\n".to_vec(), b",-2.5\r\n".to_vec(), b"(3492890652409043852930850943825024385\r\n".to_vec(),
        b"=15\r\ntxt:Some string\r\n".to_vec(), b"!21\r\nSYNTAX invalid syntax\r\n".to_vec(),
        b"|1\r\n$5\r\nttl-1\r\n:3600\r\n$5\r\nvalue\r\n".to_vec(),
    ]
    .concat();
    let whole = parse_all(&bytes, Limits::default()).unwrap();
    // Sixteen values, with the ones a lost or doubled split would spoil pinned by hand.
    assert_eq!(whole.len(), 16);
    assert_eq!(whole[5], Value::Array(Some(vec![Value::BulkString(Some(b"a".to_vec())), Value::Array(Some(vec![Value::Integer(1), Value::Array(None)]))])));
    assert_eq!(whole[15], Value::Attribute { attributes: vec![(Value::BulkString(Some(b"ttl-1".to_vec())), Value::Integer(3600))], reply: Box::new(Value::BulkString(Some(b"value".to_vec()))) });
    for at in 0..=bytes.len() {
        assert_eq!(parse_in_two(&bytes, at, Limits::default()), Ok(whole.clone()), "cut at {at}");
    }
    // And one byte at a time, which is every cut at once.
    assert_eq!(parse_byte_by_byte(&bytes, Limits::default()), Ok(whole));
}

#[test]
fn a_short_reply_cut_at_every_pair_of_positions_gives_the_same_value() {
    let bytes: &[u8] = b"*2\r\n:1\r\n$-1\r\n";
    let whole = parse_all(bytes, Limits::default()).unwrap();
    assert_eq!(whole, vec![Value::Array(Some(vec![Value::Integer(1), Value::BulkString(None)]))]);
    // Three pieces, cut at every two positions: an aggregate still open across two reads is finished by the third.
    for first in 0..=bytes.len() {
        for second in first..=bytes.len() {
            assert_eq!(parse_in_three(bytes, first, second, Limits::default()), Ok(whole.clone()), "cuts at {first}, {second}");
        }
    }
}

#[test]
fn a_malformed_reply_cut_at_every_position_gives_the_same_error() {
    // A cut can only delay an error, never change it: the bytes are the same ones whichever read brought them.
    let cases: Vec<Vec<u8>> = vec![
        b"?\r\n".to_vec(), b"+bad\n".to_vec(), b"+bad\rX".to_vec(), b":12a\r\n".to_vec(), b"$-2\r\n".to_vec(),
        b"$2\r\nabX\r\n".to_vec(), b"#x\r\n".to_vec(), b"=3\r\nab\r\n".to_vec(), b"%-1\r\n".to_vec(), b"!2\r\nabXX".to_vec(),
    ];
    for bytes in cases {
        let whole = parse_all(&bytes, Limits::default());
        assert!(whole.is_err(), "{bytes:?}");
        for at in 0..=bytes.len() {
            assert_eq!(parse_in_two(&bytes, at, Limits::default()), whole, "{bytes:?} cut at {at}");
        }
    }
}

#[test]
fn after_a_protocol_error_the_parser_keeps_returning_it() {
    // The stream cannot be read on: the same error comes back, and more bytes do not clear it.
    let mut parser = Parser::new(Limits::default());
    let failed: Result<Option<Value>, Error> = Err(Error::Protocol("an unknown reply type"));
    parser.feed(b"?\r\n");
    assert_eq!(parser.next_value(), failed);
    assert_eq!(parser.next_value(), failed);
    parser.feed(b"+OK\r\n");
    assert_eq!(parser.next_value(), failed);
}

// ---- the errors the parser names ----

#[test]
fn an_unknown_type_byte_is_a_protocol_error() {
    // Every type byte of RESP2 and RESP3 has a case; anything else is not this protocol.
    assert_eq!(parse_all(b"?\r\n", Limits::default()), Err(Error::Protocol("an unknown reply type")));
    assert_eq!(parse_all(b"hello\r\n", Limits::default()), Err(Error::Protocol("an unknown reply type")));
}

#[test]
fn a_line_that_does_not_end_with_crlf_is_a_protocol_error() {
    // Every line ends with CRLF, and the message says which half is wrong, even when a CRLF comes later.
    assert_eq!(parse_all(b"+bad\n", Limits::default()), Err(Error::Protocol("a line ends with a bare \\n")));
    assert_eq!(parse_all(b"+bad\rX", Limits::default()), Err(Error::Protocol("a line ends with a bare \\r")));
    assert_eq!(parse_all(b"+bad\r\r\n", Limits::default()), Err(Error::Protocol("a line ends with a bare \\r")));
}

#[test]
fn a_simple_string_that_is_not_utf8_is_a_protocol_error() {
    // A simple string is held as text, so it must be UTF-8; an error reply is bytes and is decoded lossily instead.
    assert_eq!(parse_all(b"+\xff\r\n", Limits::default()), Err(Error::Protocol("a simple string is not UTF-8")));
    assert_eq!(parse_all(b"-\xff\xfe\r\n", Limits::default()).unwrap(), vec![Value::Error("\u{fffd}\u{fffd}".to_string())]);
}

#[test]
fn an_integer_line_that_is_not_a_decimal_i64_is_a_protocol_error() {
    // One past either end of the range, no digits, a sign with nothing after it, a letter, a space, a second sign.
    let cases: Vec<&[u8]> = vec![b":9223372036854775808\r\n", b":-9223372036854775809\r\n", b":\r\n", b":-\r\n", b":+\r\n", b":12a\r\n", b": 12\r\n", b":--12\r\n"];
    for bytes in cases {
        assert_eq!(parse_all(bytes, Limits::default()), Err(Error::Protocol("an integer is not a decimal number")), "{bytes:?}");
    }
}

#[test]
fn a_bulk_header_and_body_must_be_a_length_and_a_crlf() {
    // The header line must be a decimal number.
    let cases: Vec<&[u8]> = vec![b"$x\r\n", b"$\r\n", b"$-\r\n", b"$1.5\r\n"];
    for bytes in cases {
        assert_eq!(parse_all(bytes, Limits::default()), Err(Error::Protocol("a bulk length is not a decimal number")), "{bytes:?}");
    }
    // `-1` is the null and -2 and under is not a length; the two bytes after the body are where the length says.
    assert_eq!(parse_all(b"$-2\r\n", Limits::default()), Err(Error::Protocol("a negative bulk length")));
    assert_eq!(parse_all(b"$2\r\nabX\r\n", Limits::default()), Err(Error::Protocol("a bulk string is not followed by \\r\\n")));
    // A body still short of its length is only unfinished, not wrong.
    assert_eq!(parse_all(b"$2\r\nab", Limits::default()), Ok(Vec::new()));
}

#[test]
fn a_null_that_is_not_exactly_underscore_is_a_protocol_error() {
    assert_eq!(parse_all(b"_x\r\n", Limits::default()), Err(Error::Protocol("a null is not exactly _\\r\\n")));
    assert_eq!(parse_all(b"_ \r\n", Limits::default()), Err(Error::Protocol("a null is not exactly _\\r\\n")));
}

#[test]
fn a_boolean_that_is_neither_t_nor_f_is_a_protocol_error() {
    // Neither case of `true`, a digit, a long word and nothing at all are all refused.
    let cases: Vec<&[u8]> = vec![b"#x\r\n", b"#T\r\n", b"#F\r\n", b"#\r\n", b"#1\r\n", b"#true\r\n"];
    for bytes in cases {
        assert_eq!(parse_all(bytes, Limits::default()), Err(Error::Protocol("a boolean is not #t or #f")), "{bytes:?}");
    }
}

#[test]
fn a_double_line_that_is_not_a_number_is_a_protocol_error() {
    // A word that no number parses to, and bytes that are not text at all.
    assert_eq!(parse_all(b",abc\r\n", Limits::default()), Err(Error::Protocol("a double is not a number")));
    assert_eq!(parse_all(b",\xff\r\n", Limits::default()), Err(Error::Protocol("a double is not ASCII")));
}

#[test]
fn a_big_number_that_is_not_digits_is_a_protocol_error() {
    // One `-` at the front is allowed and nothing else: no empty number, no `+`, no letter, no space.
    let cases: Vec<&[u8]> = vec![b"(\r\n", b"(-\r\n", b"(+12\r\n", b"(12a\r\n", b"(1 2\r\n", b"(--1\r\n"];
    for bytes in cases {
        assert_eq!(parse_all(bytes, Limits::default()), Err(Error::Protocol("a big number is not digits")), "{bytes:?}");
    }
}

#[test]
fn a_verbatim_string_needs_a_format_a_colon_and_a_crlf() {
    // The length covers the three letters of the format, its `:` and the data, so 4 is the least one.
    assert_eq!(parse_all(b"=-2\r\n", Limits::default()), Err(Error::Protocol("a negative verbatim length")));
    assert_eq!(parse_all(b"=3\r\nabc\r\n", Limits::default()), Err(Error::Protocol("a verbatim string is shorter than its format")));
    // The fourth byte is the `:`, and the body must then end at a CRLF.
    assert_eq!(parse_all(b"=7\r\ntxtXabc\r\n", Limits::default()), Err(Error::Protocol("a verbatim string has no ':' after its format")));
    assert_eq!(parse_all(b"=4\r\ntxt:XX", Limits::default()), Err(Error::Protocol("a verbatim string is not followed by \\r\\n")));
}

#[test]
fn a_blob_error_needs_a_length_and_a_crlf() {
    assert_eq!(parse_all(b"!x\r\n", Limits::default()), Err(Error::Protocol("a blob error length is not a decimal number")));
    assert_eq!(parse_all(b"!-1\r\n", Limits::default()), Err(Error::Protocol("a negative blob error length")));
    assert_eq!(parse_all(b"!2\r\nabXX", Limits::default()), Err(Error::Protocol("a blob error is not followed by \\r\\n")));
}

#[test]
fn an_aggregate_count_must_be_a_count_and_only_an_array_may_have_a_negative_one() {
    // Each aggregate names its own count line, so a bad one says which type it was in.
    assert_eq!(parse_all(b"*x\r\n", Limits::default()), Err(Error::Protocol("an array count is not a decimal number")));
    assert_eq!(parse_all(b"%x\r\n", Limits::default()), Err(Error::Protocol("a map count is not a decimal number")));
    assert_eq!(parse_all(b"~x\r\n", Limits::default()), Err(Error::Protocol("a set count is not a decimal number")));
    assert_eq!(parse_all(b">x\r\n", Limits::default()), Err(Error::Protocol("a push count is not a decimal number")));
    assert_eq!(parse_all(b"|x\r\n", Limits::default()), Err(Error::Protocol("an attribute count is not a decimal number")));
    // RESP2 gives a null form to an array and a bulk string alone, so the others have a message of their own.
    assert_eq!(parse_all(b"%-1\r\n", Limits::default()), Err(Error::Protocol("a negative map count")));
    assert_eq!(parse_all(b"~-1\r\n", Limits::default()), Err(Error::Protocol("a negative set count")));
    assert_eq!(parse_all(b">-1\r\n", Limits::default()), Err(Error::Protocol("a negative push count")));
    assert_eq!(parse_all(b"|-1\r\n", Limits::default()), Err(Error::Protocol("a negative attribute count")));
    // An array under -1 is not a count at all, and it says so with the message of a bad count line.
    assert_eq!(parse_all(b"*-2\r\n", Limits::default()), Err(Error::Protocol("an array count is not a decimal number")));
}

#[test]
fn the_errors_of_a_reply_say_which_rule_was_broken_and_which_leave_the_connection_usable() {
    // `error.rs`: neither error of a reply leaves the connection usable.
    let error = Error::Protocol("an unknown reply type");
    assert_eq!((error.to_string(), error.leaves_connection_usable()), ("protocol error: an unknown reply type".to_string(), false));
    let error = Error::TooLarge("too many elements in a reply");
    assert_eq!((error.to_string(), error.leaves_connection_usable()), ("too large: too many elements in a reply".to_string(), false));
    // A server error and our own refusal are whole replies, so the connection carries on.
    assert_eq!(Error::Server("ERR out of range".to_string()).to_string(), "server error: ERR out of range");
    assert!(Error::Server(String::new()).leaves_connection_usable());
    assert_eq!(Error::BadRequest("too long").to_string(), "bad request: too long");
    assert!(Error::BadRequest("too long").leaves_connection_usable());
}

// ---- the limits of a reply ----

#[test]
fn the_default_limits_are_the_ones_documented() {
    let limits = Limits::default();
    assert_eq!(limits.max_depth, 64);
    assert_eq!(limits.max_elements, 1_000_000);
    assert_eq!(limits.max_bulk, 64 * 1024 * 1024); // 67_108_864
    assert_eq!(limits.max_line, 64 * 1024); // 65_536
    assert_eq!(limits.max_reply, 128 * 1024 * 1024); // 134_217_728
}

#[test]
fn the_depth_limit_admits_exactly_its_number_of_arrays() {
    // Sixty-four arrays one inside the other put the integer at depth 64, which is the limit.
    let mut expected = Value::Integer(1);
    for _ in 0..64 {
        expected = Value::Array(Some(vec![expected]));
    }
    assert_eq!(parse_all(&nested_integers(64), Limits::default()), Ok(vec![expected]));
    // One array more puts it at depth 65, and there is no value to give.
    assert_eq!(parse_all(&nested_integers(65), Limits::default()), Err(Error::TooLarge("the nesting depth of a reply")));
    // An aggregate of no element is finished at its header, so it is read even at depth 0; an element inside one
    // would be at depth 1, over the limit.
    let zero = Limits { max_depth: 0, ..Limits::default() };
    assert_eq!(parse_all(b"*0\r\n", zero), Ok(vec![Value::Array(Some(Vec::new()))]));
    assert_eq!(parse_all(b"*-1\r\n", zero), Ok(vec![Value::Array(None)]));
    assert_eq!(parse_all(b"*1\r\n:1\r\n", zero), Err(Error::TooLarge("the nesting depth of a reply")));
}

#[test]
fn the_element_budget_admits_a_header_that_claims_exactly_it_and_a_map_entry_costs_two() {
    // An element costs one, so a header of exactly the budget is taken and one more is refused; the count line alone
    // is enough to know it.
    let limits = Limits { max_elements: 2, ..Limits::default() };
    assert_eq!(parse_all(b"*2\r\n:1\r\n:2\r\n", limits), Ok(vec![Value::Array(Some(vec![Value::Integer(1), Value::Integer(2)]))]));
    assert_eq!(parse_all(b"*3\r\n", limits), Err(Error::TooLarge("too many elements in a reply")));
    assert_eq!(parse_all(b"*3\r\n:1\r\n:2\r\n:3\r\n", limits), Err(Error::TooLarge("too many elements in a reply")));
    // The budget is for the whole reply: two arrays of two elements hold six values between them, though each fits four.
    let limits = Limits { max_elements: 4, ..Limits::default() };
    let inner = array(&[integer(1), integer(2)]);
    assert_eq!(parse_all(&array(&[inner.clone(), inner]), limits), Err(Error::TooLarge("too many elements in a reply")));
    // A map entry counts as its key and its value: two entries are four values and fit.
    assert_eq!(parse_all(b"%2\r\n+a\r\n:1\r\n+b\r\n:2\r\n", limits).unwrap(), vec![Value::Map(vec![(Value::SimpleString("a".to_string()), Value::Integer(1)), (Value::SimpleString("b".to_string()), Value::Integer(2))])]);
    // Three entries are six; an attribute's reply costs one more on top of its pairs.
    assert_eq!(parse_all(b"%3\r\n", limits), Err(Error::TooLarge("too many elements in a reply")));
    assert_eq!(parse_all(b"|2\r\n", Limits { max_elements: 3, ..Limits::default() }), Err(Error::TooLarge("too many elements in a reply")));
}

#[test]
fn the_bulk_limit_admits_a_bulk_of_exactly_its_size_and_covers_every_body() {
    let limits = Limits { max_bulk: 4, ..Limits::default() };
    assert_eq!(parse_all(b"$4\r\nhell\r\n", limits), Ok(vec![Value::BulkString(Some(b"hell".to_vec()))]));
    assert_eq!(parse_all(b"$5\r\nhello\r\n", limits), Err(Error::TooLarge("a bulk string from the server")));
    // The default limit is 64 MiB exactly: that length is taken and its body waited for, one byte more is refused at
    // the header, before anything is allocated for a body that can never be allowed.
    let mut parser = Parser::new(Limits::default());
    parser.feed(b"$67108864\r\n");
    assert_eq!(parser.next_value(), Ok(None));
    let mut parser = Parser::new(Limits::default());
    parser.feed(b"$67108865\r\n");
    assert_eq!(parser.next_value(), Err(Error::TooLarge("a bulk string from the server")));
    // The same limit is the one on a blob error's body and a big number's digits, at it and one byte over.
    let limits = Limits { max_bulk: 3, ..Limits::default() };
    assert_eq!(parse_all(b"!3\r\nabc\r\n", limits), Ok(vec![Value::BlobError(b"abc".to_vec())]));
    assert_eq!(parse_all(b"(123\r\n", limits), Ok(vec![Value::BigNumber("123".to_string())]));
    assert_eq!(parse_all(b"!4\r\nabcd\r\n", limits), Err(Error::TooLarge("a blob error from the server")));
    assert_eq!(parse_all(b"(1234\r\n", limits), Err(Error::TooLarge("a big number from the server")));
    // A verbatim string is four bytes at the least, so a limit of 3 refuses every one of them as too large.
    assert_eq!(parse_all(b"=4\r\nmk:a\r\n", limits), Err(Error::TooLarge("a verbatim string from the server")));
}

#[test]
fn the_line_limit_admits_a_line_of_exactly_its_length() {
    let limits = Limits { max_line: 4, ..Limits::default() };
    // The type byte is framing, not part of the line.
    assert_eq!(parse_all(b"+abcd\r\n", limits), Ok(vec![Value::SimpleString("abcd".to_string())]));
    assert_eq!(parse_all(b"-abcd\r\n", limits), Ok(vec![Value::Error("abcd".to_string())]));
    assert_eq!(parse_all(b":1234\r\n", limits), Ok(vec![Value::Integer(1234)]));
    // The limit is on lines: a body of ten bytes is not one, and its header line says `10`.
    assert_eq!(parse_all(b"$10\r\n0123456789\r\n", limits), Ok(vec![Value::BulkString(Some(b"0123456789".to_vec()))]));
    // A limit of one takes a one-digit header and refuses a two-digit one.
    let one = Limits { max_line: 1, ..Limits::default() };
    assert_eq!(parse_all(b"$5\r\nhello\r\n", one), Ok(vec![Value::BulkString(Some(b"hello".to_vec()))]));
    assert_eq!(parse_all(b":7\r\n", one), Ok(vec![Value::Integer(7)]));
    assert_eq!(parse_all(b"$10\r\n", one), Err(Error::TooLarge("a line from the server")));
    // One byte more on any kind of line.
    let too_long: Vec<&[u8]> = vec![b"+abcde\r\n", b"-abcde\r\n", b":12345\r\n", b"*12345\r\n", b"$12345\r\n"];
    for bytes in too_long {
        assert_eq!(parse_all(bytes, limits), Err(Error::TooLarge("a line from the server")), "{bytes:?}");
    }
    // A line that never ends cannot grow the parser either: once five bytes prove the limit of four broken, the error
    // comes without waiting for a CRLF that a hostile server may never send.
    let mut parser = Parser::new(limits);
    parser.feed(b"+1234");
    assert_eq!(parser.next_value(), Ok(None));
    parser.feed(b"5");
    assert_eq!(parser.next_value(), Err(Error::TooLarge("a line from the server")));
}

#[test]
fn the_reply_limit_is_its_size_whether_the_reply_is_complete_or_not() {
    // `$3\r\nabc\r\n` is nine bytes: the `$`, the digit, the CRLF, three bytes of body and a CRLF.
    assert_eq!(parse_all(b"$3\r\nabc\r\n", Limits { max_reply: 9, ..Limits::default() }), Ok(vec![Value::BulkString(Some(b"abc".to_vec()))]));
    assert_eq!(parse_all(b"$3\r\nabc\r\n", Limits { max_reply: 8, ..Limits::default() }), Err(Error::TooLarge("a reply from the server")));
    // `$5\r\nabc` is seven bytes: at a limit of seven and still unfinished. One byte more and the reply that would have
    // to finish is over the limit, whether or not its body ever comes.
    let mut parser = Parser::new(Limits { max_reply: 7, ..Limits::default() });
    parser.feed(b"$5\r\nabc");
    assert_eq!(parser.next_value(), Ok(None));
    parser.feed(b"d");
    assert_eq!(parser.next_value(), Err(Error::TooLarge("a reply from the server")));
    // The same eight bytes within a limit of eight are simply unfinished.
    let mut parser = Parser::new(Limits { max_reply: 8, ..Limits::default() });
    parser.feed(b"$5\r\nabcd");
    assert_eq!((parser.next_value(), parser.has_pending()), (Ok(None), true));
}

// ---- the writer of a command ----

#[test]
fn a_command_is_its_count_then_a_length_for_each_argument() {
    // `*N\r\n`, then for each argument `$len\r\n`, the bytes and CRLF: a length in front of every argument.
    assert_eq!(command(&[b"PING"]), b"*1\r\n$4\r\nPING\r\n".to_vec());
    assert_eq!(command(&[b"DEL", b"a", b"bc"]), b"*3\r\n$3\r\nDEL\r\n$1\r\na\r\n$2\r\nbc\r\n".to_vec());
    // No argument at all is an array of none; an empty argument keeps its own zero length and is not that.
    assert_eq!(command(&[]), b"*0\r\n".to_vec());
    assert_eq!(command(&[b""]), b"*1\r\n$0\r\n\r\n".to_vec());
    assert_eq!(command(&[b"SET", b"k", b""]), b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$0\r\n\r\n".to_vec());
    // Eleven arguments, each with its own `$2`: the count line is `*11`.
    let args: Vec<&[u8]> = vec![b"MSET", b"k0", b"k1", b"k2", b"k3", b"k4", b"v0", b"v1", b"v2", b"v3", b"v4"];
    assert_eq!(command(&args), b"*11\r\n$4\r\nMSET\r\n$2\r\nk0\r\n$2\r\nk1\r\n$2\r\nk2\r\n$2\r\nk3\r\n$2\r\nk4\r\n$2\r\nv0\r\n$2\r\nv1\r\n$2\r\nv2\r\n$2\r\nv3\r\n$2\r\nv4\r\n".to_vec());
}

#[test]
fn a_binary_argument_is_framed_by_its_length() {
    // A `\r\n` and a `$` inside an argument can neither end it nor start another one: only the length is read.
    let written = command(&[b"SET", b"k", b"a\r\n\x00\xff$9\r\n"]);
    assert_eq!(written, b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$9\r\na\r\n\x00\xff$9\r\n\r\n".to_vec());
    // Read back, the argument is exactly those nine bytes, not the commands it looks like.
    assert_eq!(parse_all(&written, Limits::default()).unwrap(), vec![Value::Array(Some(vec![Value::BulkString(Some(b"SET".to_vec())), Value::BulkString(Some(b"k".to_vec())), Value::BulkString(Some(b"a\r\n\x00\xff$9\r\n".to_vec()))]))]);
}

#[test]
fn a_command_written_is_read_back_as_its_arguments() {
    let written = command(&[b"HSET", b"user", b"name", b"alice"]);
    assert_eq!(written, b"*4\r\n$4\r\nHSET\r\n$4\r\nuser\r\n$4\r\nname\r\n$5\r\nalice\r\n".to_vec());
    let expected = vec![Value::Array(Some(vec![Value::BulkString(Some(b"HSET".to_vec())), Value::BulkString(Some(b"user".to_vec())), Value::BulkString(Some(b"name".to_vec())), Value::BulkString(Some(b"alice".to_vec()))]))];
    assert_eq!(parse_all(&written, Limits::default()).unwrap(), expected);
    // The same at one byte per read, which is how a server sees a slow client.
    assert_eq!(parse_byte_by_byte(&written, Limits::default()).unwrap(), expected);
}

// ---- what a value gives the caller, and the expiry a `PTTL` names ----

#[test]
fn a_ttl_names_the_three_answers_of_pttl() {
    // `PTTL` answers -2, -1 or the milliseconds left, which `collections.rs` turns into these three.
    assert_eq!((format!("{:?}", Ttl::Missing), format!("{:?}", Ttl::Persistent)), ("Missing".to_string(), "Persistent".to_string()));
    assert!(matches!(Ttl::Expires(Duration::from_millis(1500)), Ttl::Expires(left) if left == Duration::from_millis(1500)));
    assert_ne!(Ttl::Expires(Duration::from_millis(1500)), Ttl::Expires(Duration::from_millis(1501)));
    assert_ne!(Ttl::Expires(Duration::from_millis(1500)), Ttl::Persistent);
    // A `Ttl` is `Copy`: it stays usable after being given away.
    let ttl = Ttl::Expires(Duration::from_millis(1500));
    let given = ttl;
    assert_eq!(given, ttl);
}

#[test]
fn a_value_says_its_integer_and_its_text_only_where_it_has_one() {
    // `as_i64` is the integer of an `Integer` and of nothing else; `as_str` is the text of a simple string, of a bulk
    // string or of a verbatim string when those bytes are UTF-8, and none of the rest.
    let integer = parse_all(b":-7\r\n", Limits::default()).unwrap().remove(0);
    assert_eq!((integer.as_i64(), integer.as_str()), (Some(-7), None));
    assert_eq!(Value::Integer(-7).as_i64(), Some(-7));
    assert_eq!((Value::SimpleString("OK".to_string()).as_i64(), Value::SimpleString("OK".to_string()).as_str()), (None, Some("OK")));
    assert_eq!(Value::BulkString(Some(b"a b".to_vec())).as_str(), Some("a b"));
    // A verbatim string is a value with text too: its three-letter format, its `:` and its data together.
    let verbatim = parse_all(b"=4\r\ntxt:\r\n", Limits::default()).unwrap().remove(0);
    assert_eq!(verbatim.as_str(), Some("txt:"));
    // Bytes that are not UTF-8 have no text, and a null has neither text nor integer.
    assert_eq!(Value::BulkString(Some(vec![0xff])).as_str(), None);
    assert_eq!((Value::BulkString(None).as_str(), Value::Null.as_str(), Value::Null.as_i64()), (None, None, None));
}

#[test]
fn a_long_argument_carries_its_own_length_in_decimal() {
    // The header of an argument is its length in decimal however long the argument is, and the body follows whole:
    // 65 536 bytes, one past the 16-bit length form that a frame has and a command does not.
    let argument = vec![b'a'; 65536];
    let written = command(&[&argument]);
    assert_eq!(&written[..11], b"*1\r\n$65536\r\n");
    assert_eq!(written.len(), 11 + 65536 + 2);
    // Read back, it is one bulk string of exactly those bytes and not 65 536 arguments.
    let read = parse_all(&written, Limits::default()).unwrap();
    assert_eq!(read, vec![Value::Array(Some(vec![Value::BulkString(Some(argument))]))]);
}
