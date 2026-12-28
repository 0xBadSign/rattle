//! The rest of what the `response` module doc claims: the status line, the
//! white space around a field, where the body ends (RFC 9112 section 6.3),
//! the limits of a head, and an answer that is cut short at any byte.

use crate::response::{chunk_error, chunk_limits, framing, parse_head, version_of, Framing, Head, Parsed};
use crate::{receive, Error, Options, Response, MAX_INTERIM};
use http::chunked;
use std::io::Cursor;

fn options() -> Options {
    Options::default()
}

fn head_of(text: &str) -> Head {
    match parse_head(text.as_bytes(), &options()) {
        Ok(Parsed::Done(head, used)) => {
            assert_eq!(used, text.len(), "{text:?}");
            head
        }
        other => panic!("{text:?} gave {other:?}"),
    }
}

fn framed(method: &str, status: u16, fields: &[(&str, &str)]) -> Result<Framing, Error> {
    framed_with(method, status, fields, &Options { max_body: 1000, ..options() })
}

fn framed_with(method: &str, status: u16, fields: &[(&str, &str)], limits: &Options) -> Result<Framing, Error> {
    let headers = fields.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
    framing(method, &Head { status, headers }, limits)
}

#[test]
fn a_refusal_of_the_chunked_decoder_has_the_name_this_client_gives_it() {
    // A broken chunked body is not an answer, a body over the limit is too
    // large, and a size line or a trailer section over it is too large.
    assert_eq!(chunk_error(chunked::Error::Malformed), Error::Malformed("the chunked coding"));
    assert_eq!(chunk_error(chunked::Error::BodyTooLarge), Error::TooLarge("the body"));
    assert_eq!(chunk_error(chunked::Error::LineTooLong), Error::TooLarge("a chunk size line or the trailers"));
}

#[test]
fn the_chunked_limits_are_the_limits_of_the_options() {
    let limits = Options { max_body: 5, max_head: 7, max_headers: 3, ..options() };
    let chunked = chunk_limits(&limits);
    assert_eq!((chunked.max_body, chunked.max_line), (5, 7));
    // `max_head` bounds the trailer section too, and `max_headers` its fields.
    assert_eq!((chunked.max_trailer_bytes, chunked.max_trailers), (7, 3));
}

#[test]
fn a_head_is_read_up_to_its_blank_line_and_no_further() {
    // The blank line ends the head; what follows is the body, or the next
    // answer on a connection that was kept.
    let input = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhel";
    let Ok(Parsed::Done(head, used)) = parse_head(input.as_bytes(), &options()) else { panic!() };
    assert_eq!(used, 38);
    assert_eq!(&input[used..], "hel");
    assert_eq!(head.status, 200);
    let two = "HTTP/1.1 200 OK\r\n\r\nHTTP/1.1 500 O\r\n\r\n";
    let Ok(Parsed::Done(head, used)) = parse_head(two.as_bytes(), &options()) else { panic!() };
    assert_eq!((head.status, used), (200, 19));
    // No blank line at all is not a head yet, and no byte is a head either.
    assert_eq!(parse_head(b"", &options()), Ok(Parsed::Incomplete));
    assert_eq!(parse_head(b"HTTP/1.1 200 OK\r\n", &options()), Ok(Parsed::Incomplete));
}

#[test]
fn every_prefix_of_a_head_with_fields_is_incomplete_never_a_head() {
    let input = "HTTP/1.0 204 No Content\r\nX-A: 1\r\nX-B: two\r\n\r\n";
    for cut in 0..input.len() {
        assert_eq!(parse_head(&input.as_bytes()[..cut], &options()), Ok(Parsed::Incomplete), "cut at {cut}");
    }
    assert!(matches!(parse_head(input.as_bytes(), &options()), Ok(Parsed::Done(..))));
}

#[test]
fn white_space_around_a_field_value_is_trimmed_but_nothing_inside_it() {
    // RFC 9112 section 5.1: optional white space (SP and HTAB) may follow the
    // colon and precede the value; it is no part of the value.
    let head = head_of("HTTP/1.1 200 OK\r\nA:\t v \t\r\nB:\r\nC:  a  b  \r\n\r\n");
    assert_eq!(head.header("a"), Some("v"));
    assert_eq!(head.header("b"), Some(""));
    assert_eq!(head.header("c"), Some("a  b"));
    // Only SP and HTAB are white space here: a vertical tab is neither, and
    // is refused in a value rather than trimmed away.
    assert!(matches!(parse_head(b"HTTP/1.1 200 OK\r\nX: a\x0bb\r\n\r\n", &options()), Err(Error::Malformed(_))));
    assert!(matches!(parse_head(b"HTTP/1.1 200 OK\r\nX: a\x0b\r\n\r\n", &options()), Err(Error::Malformed(_))));
}

#[test]
fn a_field_name_keeps_its_case_and_may_not_have_a_space_before_the_colon() {
    // RFC 9112 section 5.1: a field name is a token, and no white space may
    // come between it and the colon.
    let head = head_of("HTTP/1.1 200 OK\r\nX-Id: 7\r\nx-id: 8\r\n\r\n");
    assert_eq!(head.header("x-id"), Some("7"));
    assert_eq!(head.header("X-ID"), Some("7"));
    assert_eq!(head.headers[0].0, "X-Id");
    assert_eq!(head.headers[1].0, "x-id");
    for line in ["Host : x", "X\tY: 1", " X: 1", "X Y: 1", "X/Y: 1"] {
        let wire = format!("HTTP/1.1 200 OK\r\n{line}\r\n\r\n");
        assert!(matches!(parse_head(wire.as_bytes(), &options()), Err(Error::Malformed(_))), "{line:?}");
    }
}

#[test]
fn the_status_line_is_three_digits_a_space_and_a_plain_reason() {
    // RFC 9112 section 4: the status code is three DIGITs, and a reason
    // phrase, when there is one, follows a space and holds no control byte.
    for (line, status) in [
        ("HTTP/1.1 200 OK", 200),
        ("HTTP/1.1 204", 204),
        ("HTTP/1.1 200 ", 200),
        ("HTTP/1.0 200 OK", 200),
        ("HTTP/1.1 100 Continue", 100),
        ("HTTP/1.1 999 Whatever", 999),
        ("HTTP/1.1 404 Not Found: the page", 404),
    ] {
        assert_eq!(head_of(&format!("{line}\r\n\r\n")).status, status, "{line:?}");
    }
    for line in [
        "HTTP/1.1 20 OK",
        "HTTP/1.1 2000 OK",
        "HTTP/1.1 099 No",
        "HTTP/1.1 000 No",
        "HTTP/1.1  200 OK",
        "HTTP/1.1 200\tOK",
        "HTTP/1.1 200 O\u{7f}K",
        "HTTP/2.0 200 OK",
        "HTTP/1.2 200 OK",
        "http/1.1 200 OK",
        "200 OK",
        "HTTP/1.1",
    ] {
        let wire = format!("{line}\r\n\r\n");
        assert!(matches!(parse_head(wire.as_bytes(), &options()), Err(Error::Malformed(_))), "{line:?}");
    }
}

#[test]
fn the_version_of_a_head_is_the_one_of_its_status_line() {
    assert_eq!(version_of(b"HTTP/1.1 200 OK\r\n\r\n"), (1, 1));
    assert_eq!(version_of(b"HTTP/1.0 200 OK\r\n\r\n"), (1, 0));
    assert_eq!(version_of(b"HTTP/1.0 500 Oops\r\nX: y\r\n\r\n"), (1, 0));
    assert_eq!(version_of(b"HTTP/1.1 100 Continue\r\n\r\n"), (1, 1));
}

#[test]
fn the_body_ends_where_the_fields_and_the_method_say() {
    // RFC 9112 section 6.3: none for HEAD, 204 and 304; the single
    // `Content-Length`; chunked coding; else the end of the connection.
    assert_eq!(framed("HEAD", 200, &[]), Ok(Framing::None));
    assert_eq!(framed("HEAD", 200, &[("Content-Length", "5")]), Ok(Framing::None));
    assert_eq!(framed("GET", 204, &[]), Ok(Framing::None));
    assert_eq!(framed("GET", 304, &[]), Ok(Framing::None));
    assert_eq!(framed("GET", 200, &[]), Ok(Framing::UntilClose));
    assert_eq!(framed("GET", 200, &[("Content-Length", "0")]), Ok(Framing::Length(0)));
    assert_eq!(framed("GET", 200, &[("Content-Length", "5")]), Ok(Framing::Length(5)));
    // Digits with a leading zero are a number, as RFC 9110 section 8.6 says.
    assert_eq!(framed("GET", 200, &[("Content-Length", "007")]), Ok(Framing::Length(7)));
    // Two lengths that are the same number are not a disagreement.
    assert_eq!(framed("GET", 200, &[("Content-Length", "5"), ("Content-Length", "005")]), Ok(Framing::Length(5)));
    // The coding is a token, matched without regard to case.
    assert_eq!(framed("GET", 200, &[("Transfer-Encoding", "chunked")]), Ok(Framing::Chunked));
    assert_eq!(framed("GET", 200, &[("Transfer-Encoding", "CHUNKED")]), Ok(Framing::Chunked));
    assert_eq!(framed("GET", 200, &[("transfer-encoding", "Chunked")]), Ok(Framing::Chunked));
}

#[test]
fn a_head_that_could_end_the_body_in_two_places_is_refused() {
    let malformed = |method: &str, status: u16, fields: &[(&str, &str)]| {
        assert!(
            matches!(framed(method, status, fields), Err(Error::Malformed(_))),
            "{method} {status} {fields:?} gave {:?}",
            framed(method, status, fields)
        );
    };
    malformed("GET", 200, &[("Content-Length", "5"), ("Transfer-Encoding", "chunked")]);
    malformed("GET", 200, &[("Transfer-Encoding", "chunked"), ("Content-Length", "5")]);
    malformed("GET", 200, &[("Content-Length", "5"), ("Content-Length", "6")]);
    malformed("GET", 200, &[("Content-Length", "5"), ("Content-Length", " 5")]);
    malformed("GET", 200, &[("Transfer-Encoding", "gzip")]);
    malformed("GET", 200, &[("Transfer-Encoding", "chunked, chunked")]);
    malformed("GET", 200, &[("Transfer-Encoding", "chunked"), ("Transfer-Encoding", "chunked")]);
    for value in ["", " ", "-1", "+5", "5 5", "5,5", "0x5", "5.0", "five"] {
        malformed("GET", 200, &[("Content-Length", value)]);
    }
    // A status with no body is refused for none of these: nothing is read.
    assert_eq!(framed("GET", 204, &[("Content-Length", "5"), ("Transfer-Encoding", "chunked")]), Ok(Framing::None));
    assert_eq!(framed("HEAD", 200, &[("Transfer-Encoding", "gzip")]), Ok(Framing::None));
    assert_eq!(framed("GET", 304, &[("Content-Length", "x")]), Ok(Framing::None));
}

#[test]
fn a_length_over_the_body_limit_is_refused_where_the_head_is_read() {
    let limits = Options { max_body: 1000, ..options() };
    assert_eq!(framed_with("GET", 200, &[("Content-Length", "1000")], &limits), Ok(Framing::Length(1000)));
    assert_eq!(framed_with("GET", 200, &[("Content-Length", "1001")], &limits), Err(Error::TooLarge("the body")));
    assert_eq!(framed_with("GET", 200, &[("Content-Length", "0")], &Options { max_body: 0, ..options() }), Ok(Framing::Length(0)));
    // A number too big for the machine is over the limit whatever it is.
    for value in ["18446744073709551616", "99999999999999999999999999"] {
        assert!(matches!(framed_with("GET", 200, &[("Content-Length", value)], &Options { max_body: usize::MAX, ..options() }), Err(Error::TooLarge(_))), "{value}");
    }
}

#[test]
fn a_head_over_a_limit_is_refused_at_the_limit_and_not_one_byte_past_it() {
    let fits = "HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\nC: 3\r\n\r\n";
    let at = Options { max_head: fits.len(), max_headers: 3, ..options() };
    assert!(matches!(parse_head(fits.as_bytes(), &at), Ok(Parsed::Done(..))));
    // The whole head is one byte over the limit.
    assert!(matches!(parse_head(fits.as_bytes(), &Options { max_head: fits.len() - 1, ..at.clone() }), Err(Error::TooLarge(_))));
    // A prefix that has not reached the limit is still just a prefix.
    assert_eq!(parse_head(&fits.as_bytes()[..fits.len() - 2], &at), Ok(Parsed::Incomplete));
    // The fields: exactly the limit fits, one more is refused.
    assert!(matches!(parse_head(fits.as_bytes(), &Options { max_headers: 2, ..at.clone() }), Err(Error::TooLarge("the fields"))));
    let four = "HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\nC: 3\r\nD: 4\r\n\r\n";
    assert!(matches!(parse_head(four.as_bytes(), &Options { max_head: four.len(), max_headers: 3, ..at.clone() }), Err(Error::TooLarge("the fields"))));
    assert_eq!(head_of(four).headers.len(), 4);
}

/// The answer to a `GET` read from `wire`, which is an error for every cut
/// that is not the whole answer.
fn cut_everywhere(wire: &str) {
    for cut in 0..wire.len() {
        let mut reader = Cursor::new(&wire.as_bytes()[..cut]);
        let answer = receive(&mut reader, "GET", &options());
        assert!(matches!(answer, Err(Error::Malformed(_))), "cut at {cut} of {wire:?} gave {answer:?}");
    }
    let mut reader = Cursor::new(wire.as_bytes());
    assert!(receive(&mut reader, "GET", &options()).is_ok(), "{wire:?}");
}

#[test]
fn an_answer_that_is_cut_anywhere_before_its_end_is_an_error() {
    // A body that ends early is never a short answer: the caller is told.
    cut_everywhere("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello");
    cut_everywhere("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n");
    cut_everywhere("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    cut_everywhere("HTTP/1.1 204 No Content\r\n\r\n");
}

#[test]
fn an_answer_with_no_body_reads_no_body_whatever_follows_the_head() {
    // A 204, a 304 and the answer to a HEAD have no body, so bytes after the
    // head are not one.
    let cases = [
        ("GET", "HTTP/1.1 204 No Content\r\n\r\nnot a body"),
        ("GET", "HTTP/1.1 304 Not Modified\r\nContent-Length: 5\r\n\r\nnot a body"),
        ("HEAD", "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nnot a body"),
        ("HEAD", "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nnot a body"),
    ];
    for (method, wire) in cases {
        let mut reader = Cursor::new(wire.as_bytes());
        let answer = receive(&mut reader, method, &options()).unwrap_or_else(|e| panic!("{wire:?} gave {e:?}"));
        assert!(answer.body.is_empty(), "{wire:?} gave {:?}", answer.body);
    }
}

#[test]
fn a_body_with_a_length_is_read_to_that_length_and_no_further() {
    let mut reader = Cursor::new(&b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcdef"[..]);
    let answer = receive(&mut reader, "GET", &options()).unwrap();
    assert_eq!(answer.body, b"abc");
    // A chunked body is decoded, its trailers read and dropped.
    let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;a=b\r\nabc\r\n0\r\nX-T: 1\r\n\r\n";
    let mut reader = Cursor::new(&wire[..]);
    let answer = receive(&mut reader, "GET", &options()).unwrap();
    assert_eq!(answer.body, b"abc");
    // The fields of the head come through as they were sent.
    assert_eq!(answer.header("transfer-encoding"), Some("chunked"));
}

#[test]
fn a_response_finds_a_field_without_regard_to_case_and_the_first_of_two() {
    let answer = Response {
        status: 201,
        headers: vec![("X-A".into(), "1".into()), ("x-a".into(), "2".into()), ("Content-Type".into(), "text/plain".into())],
        body: Vec::new(),
    };
    assert_eq!(answer.header("X-A"), Some("1"));
    assert_eq!(answer.header("x-a"), Some("1"));
    assert_eq!(answer.header("CONTENT-TYPE"), Some("text/plain"));
    assert_eq!(answer.header("Content-Length"), None);
    assert_eq!(answer.status, 201);
}

#[test]
fn the_length_of_the_body_is_read_from_the_field_the_head_was_trimmed_to() {
    // `parse_head` trims the value, so a length written with white space
    // around it is still a number by the time `framing` sees it.
    for wire in [
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length:\t5\t\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length:   5  \r\n\r\n",
    ] {
        let head = head_of(wire);
        assert_eq!(head.header("content-length"), Some("5"), "{wire:?}");
        assert_eq!(framing("GET", &head, &options()), Ok(Framing::Length(5)), "{wire:?}");
    }
}

#[test]
fn a_head_that_is_not_utf8_is_refused_before_its_fields_are_read() {
    // RFC 9110 section 5.5 makes a field value text; a byte that is not part
    // of any text is not one this client reads.
    assert_eq!(parse_head(b"HTTP/1.1 200 OK\r\nX: \xff\r\n\r\n", &options()), Err(Error::Malformed("the head is not UTF-8")));
    assert_eq!(parse_head(b"HTTP/1.1 200 OK\r\nX\xff: y\r\n\r\n", &options()), Err(Error::Malformed("the head is not UTF-8")));
    // A refusal that comes before the text is read says what it is about.
    assert_eq!(parse_head(b"garbage\r\n\r\n", &options()), Err(Error::Malformed("the status line")));
}

#[test]
fn every_refusal_of_an_answer_says_which_part_it_is_about() {
    // The text of an error is what a caller logs or shows, so each refusal
    // names the part of the answer that was wrong, and a caller can tell a
    // cut answer from one that says two things about where it ends.
    let refused = |wire: &str, limits: &Options| match receive(&mut Cursor::new(wire.as_bytes()), "GET", limits) {
        Err(error) => error,
        Ok(answer) => panic!("{wire:?} was read as {answer:?}"),
    };
    let long = format!("HTTP/1.1 200 OK\r\nX: {}\r\n\r\n", "y".repeat(100));
    let cases: [(&str, Options, Error); 12] = [
        ("HTTP/1.1 200 OK\r\n", options(), Error::Malformed("the answer ended inside its head")),
        ("garbage\r\n\r\n", options(), Error::Malformed("the status line")),
        ("HTTP/1.1 200 OK\r\nnocolon\r\n\r\n", options(), Error::Malformed("a field line")),
        (long.as_str(), Options { max_head: 40, ..options() }, Error::TooLarge("the head")),
        ("HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\n\r\n", Options { max_headers: 1, ..options() }, Error::TooLarge("the fields")),
        ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhel", options(), Error::Malformed("the body ended early")),
        ("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel", options(), Error::Malformed("the chunked body ended early")),
        ("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nnope\r\n", options(), Error::Malformed("the chunked coding")),
        ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\nhello", options(), Error::Malformed("Content-Length beside Transfer-Encoding")),
        ("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nx", options(), Error::Malformed("a transfer coding other than a single chunked")),
        ("HTTP/1.1 200 OK\r\nContent-Length: five\r\n\r\nx", options(), Error::Malformed("Content-Length is not a number")),
        ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello!", options(), Error::Malformed("two different Content-Lengths")),
    ];
    for (wire, limits, error) in cases {
        assert_eq!(refused(wire, &limits), error, "{wire:?}");
    }
    // A body that arrives until the server closes has its limit too.
    let endless = format!("HTTP/1.1 200 OK\r\n\r\n{}", "x".repeat(20));
    assert_eq!(refused(&endless, &Options { max_body: 10, ..options() }), Error::TooLarge("the body"));
    // Past `MAX_INTERIM` 1xx answers, the run is refused rather than read on.
    let interims = "HTTP/1.1 100 Continue\r\n\r\n".repeat(MAX_INTERIM + 1);
    assert_eq!(refused(&interims, &options()), Error::TooLarge("interim answers"));
}
