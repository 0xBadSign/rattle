//! Forms read from `application/x-www-form-urlencoded` data (WHATWG URL Standard)
//! and from `multipart/form-data` (RFC 7578 over RFC 2046 section 5.1.1), and the
//! multipart bodies `Form::to_multipart` writes: the pure parts of `form.rs`,
//! with no socket, no route and no request.

use crate::form::{BadForm, Form, MAX_PARTS, MULTIPART, URLENCODED};
use crate::File;

/// `body` read as `multipart/form-data` with `boundary`.
fn multipart(boundary: &str, body: &[u8]) -> Result<Form, BadForm> {
    Form::read(&format!("{MULTIPART}; boundary={boundary}"), body)
}

/// `body` read as URL-encoded data.
fn urlencoded(body: &[u8]) -> Result<Form, BadForm> {
    Form::read(URLENCODED, body)
}

/// The 16 hex digits of the boundary a written form chose.
fn digits(content_type: &str) -> &str {
    let boundary = content_type.strip_prefix("multipart/form-data; boundary=rattle-form-").expect("a boundary of ours");
    assert_eq!(boundary.len(), 16, "{content_type}");
    boundary
}

/// `(name, value)` pairs, as `Form::fields` holds them.
fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter().map(|&(name, value)| (name.to_string(), value.to_string())).collect()
}

/// `n` URL-encoded pairs: `k0=v` to `k{n-1}=v`.
fn counted(n: usize) -> String {
    (0..n).map(|i| format!("k{i}=v")).collect::<Vec<_>>().join("&")
}

/// `n` parts of a body with boundary `b`, each the field `k{i}` holding `v`.
fn parts(n: usize) -> Vec<u8> {
    let mut body = Vec::new();
    for i in 0..n {
        body.extend_from_slice(format!("--b\r\nContent-Disposition: form-data; name=\"k{i}\"\r\n\r\nv\r\n").as_bytes());
    }
    body.extend_from_slice(b"--b--\r\n");
    body
}

#[test]
fn a_urlencoded_body_reads_its_pairs_in_order() {
    // WHATWG URL Standard, application/x-www-form-urlencoded: pairs split on `&`, each on its first `=`.
    let form = urlencoded(b"a=1&b=2&c=3").unwrap();
    assert_eq!(form.fields, pairs(&[("a", "1"), ("b", "2"), ("c", "3")]));
    assert!(form.files.is_empty());
}

#[test]
fn an_empty_urlencoded_body_has_no_fields() {
    // Nothing in the body is no pair at all, not one empty pair.
    assert_eq!(urlencoded(b""), Ok(Form::new()));
    assert_eq!(urlencoded(b"&"), Ok(Form::new()));
    assert_eq!(urlencoded(b"&&&"), Ok(Form::new()));
}

#[test]
fn a_pair_with_no_equals_sign_has_an_empty_value() {
    // WHATWG: a pair with no `=` is all name, and its value is empty.
    let form = urlencoded(b"a&b=&c").unwrap();
    assert_eq!(form.fields, pairs(&[("a", ""), ("b", ""), ("c", "")]));
    assert_eq!((form.get("a"), form.get("b"), form.get("c")), (Some(""), Some(""), Some("")));
}

#[test]
fn a_value_keeps_every_equals_sign_after_the_first() {
    // WHATWG: the name runs to the first `=`; every later `=` is a value byte.
    let form = urlencoded(b"a=b=c&d==&e=").unwrap();
    assert_eq!(form.fields, pairs(&[("a", "b=c"), ("d", "="), ("e", "")]));
}

#[test]
fn a_plus_is_a_space_and_an_escaped_plus_stays_a_plus() {
    // WHATWG: `+` is the space, and `%2B` is the byte 0x2B, a plus of its own, since the percent
    // pairs are read after the `+` has become a space.
    let form = urlencoded(b"a+b=c+d&e=%2B%2b&+=+").unwrap();
    assert_eq!(form.fields, pairs(&[("a b", "c d"), ("e", "++"), (" ", " ")]));
    assert_eq!((form.get("a b"), form.get(" ")), (Some("c d"), Some(" ")));
}

#[test]
fn percent_twenty_is_a_space_and_either_hex_case_is_one_byte() {
    // WHATWG: `%20` is the space; a pair is two hex digits, in either case.
    let form = urlencoded(b"%20=%20&x=%41%62&y=%6a%6A").unwrap();
    let want = pairs(&[(" ", " "), ("x", "Ab"), ("y", "jj")]);
    assert_eq!(form.fields, want, "0x41 is `A`, 0x62 is `b`, and 0x6a and 0x6A are both `j`");
}

#[test]
fn a_bad_percent_escape_refuses_the_whole_body() {
    // WHATWG: a `%` that two hex digits do not follow is a failure, and the body is refused as
    // a whole, not just the pair it is in.
    for body in ["a=%zz", "a=%4", "a=%", "%", "a=1&b=%G0", "a=%0G", "a=%1"] {
        assert_eq!(urlencoded(body.as_bytes()), Err(BadForm("a bad percent escape")), "{body}");
    }
    // A pair that is a byte but not UTF-8 fails the same way: a decoded pair must be text.
    assert_eq!(urlencoded(b"a=%ff"), Err(BadForm("a bad percent escape")));
    assert_eq!(urlencoded(b"a=%41"), Ok(Form::new().with("a", "A")));
}

#[test]
fn a_urlencoded_body_that_is_not_utf8_is_refused() {
    // The body is text before it is pairs: one byte that is not UTF-8 refuses it.
    assert_eq!(urlencoded(b"a=\xff"), Err(BadForm("not UTF-8")));
    assert_eq!(urlencoded(b"a=\xc3"), Err(BadForm("not UTF-8")));
    // The same character in UTF-8 is a fine value, and so is its escape.
    assert_eq!(urlencoded(b"a=\xc3\xbc").map(|f| f.fields), Ok(pairs(&[("a", "ü")])));
    assert_eq!(urlencoded(b"a=%C3%BC").map(|f| f.fields), Ok(pairs(&[("a", "ü")])));
}

#[test]
fn a_multibyte_character_is_one_percent_pair_a_byte() {
    // WHATWG: a character outside ASCII is its UTF-8 bytes, each as a pair.
    // U+2603 is E2 98 83, U+00FC is C3 BC, U+1F600 is F0 9F 98 80.
    let form = urlencoded(b"snow=%E2%98%83&u=%C3%BC&face=%F0%9F%98%80").unwrap();
    assert_eq!(form.fields, pairs(&[("snow", "☃"), ("u", "ü"), ("face", "😀")]));
    // Raw UTF-8 in the body is the same text with no escape at all.
    assert_eq!(urlencoded("snow=☃".as_bytes()), Ok(Form::new().with("snow", "☃")));
}

#[test]
fn a_repeated_name_keeps_every_value_and_get_reads_the_first() {
    // `Form::fields` is a list, so a group of checkboxes survives; `get` gives the first field of
    // a name (its doc comment), `all` gives each in order.
    let form = urlencoded(b"tag=rust&other=1&tag=web&tag=c").unwrap();
    assert_eq!(form.fields, pairs(&[("tag", "rust"), ("other", "1"), ("tag", "web"), ("tag", "c")]));
    assert_eq!((form.get("tag"), form.get("other"), form.get("none")), (Some("rust"), Some("1"), None));
    assert_eq!(form.all("tag").collect::<Vec<_>>(), ["rust", "web", "c"]);
}

#[test]
fn an_empty_name_or_an_empty_value_is_a_field_like_any() {
    // An empty pair is dropped, but `=f` is the field `` with the value `f`, and `e=` the field `e`.
    let form = urlencoded(b"=f&=&&e=").unwrap();
    assert_eq!(form.fields, pairs(&[("", "f"), ("", ""), ("e", "")]));
    assert_eq!((form.get(""), form.get("e")), (Some("f"), Some("")));
    assert_eq!(form.all("").collect::<Vec<_>>(), ["f", ""]);
}

#[test]
fn extra_ampersands_between_pairs_change_nothing() {
    // README, fuzzing: "an empty pair adds nothing", so an `&` between pairs or at either end adds none.
    let of = ["a=1", "b=%20+", "c", "=e"];
    let whole = urlencoded(of.join("&").as_bytes()).unwrap();
    assert_eq!(whole.fields.len(), 4);
    for at in 0..=of.len() {
        let mut with_empty = of.to_vec();
        with_empty.insert(at, "");
        assert_eq!(urlencoded(with_empty.join("&").as_bytes()), Ok(whole.clone()), "an empty pair at {at}");
    }
}

#[test]
fn a_body_that_is_not_a_form_encoding_is_refused() {
    for content_type in ["text/plain", "application/json", "", "multipart/mixed", "application/x-www-form-urlencodedx"] {
        assert_eq!(Form::read(content_type, b"a=1"), Err(BadForm("not a form encoding")), "{content_type:?}");
    }
    // The media type is matched whatever its case, with parameters after it.
    assert_eq!(Form::read("Application/X-WWW-Form-Urlencoded; charset=UTF-8", b"a=1"), Ok(Form::new().with("a", "1")));
    assert_eq!(Form::read("MULTIPART/FORM-DATA; boundary=b", b"--b--"), Ok(Form::new()));
}

#[test]
fn a_form_holds_at_most_max_parts_fields_and_files() {
    // README "Forms": at most 1000 fields and files, the limit allowed and the one past it refused.
    assert_eq!(MAX_PARTS, 1000);
    let full = urlencoded(counted(MAX_PARTS).as_bytes()).unwrap();
    assert_eq!((full.fields.len(), full.fields[0].0.as_str(), full.fields[MAX_PARTS - 1].0.as_str()), (MAX_PARTS, "k0", "k999"));
    assert_eq!(urlencoded(counted(MAX_PARTS + 1).as_bytes()), Err(BadForm("too many parts")));
    assert_eq!(multipart("b", &parts(MAX_PARTS)).map(|f| f.fields.len()), Ok(MAX_PARTS));
    assert_eq!(multipart("b", &parts(MAX_PARTS + 1)), Err(BadForm("too many parts")));
}

#[test]
fn one_part_reads_its_name_and_value() {
    // RFC 7578 section 4.2: a part is `Content-Disposition: form-data` with a `name`; RFC 2046
    // section 5.1.1: the blank line ends the head, and the line end before a boundary is its own.
    let form = multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--b--").unwrap();
    assert_eq!(form, Form::new().with("x", "1"));
    assert_eq!(form.get("x"), Some("1"));
}

#[test]
fn every_part_reads_in_the_order_it_was_sent() {
    // RFC 7578 section 4.7: the parts come in the order sent, and a name may be sent more than once.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"tag\"\r\n\r\nrust\r\n--b\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\n2\r\n--b\r\nContent-Disposition: form-data; name=\"tag\"\r\n\r\nweb\r\n--b--";
    let form = multipart("b", body).unwrap();
    assert_eq!(form.fields, pairs(&[("tag", "rust"), ("n", "2"), ("tag", "web")]));
    assert_eq!((form.get("tag"), form.all("tag").collect::<Vec<_>>()), (Some("rust"), vec!["rust", "web"]));
}

#[test]
fn a_part_with_a_filename_is_a_file_with_its_own_content_type() {
    // RFC 7578 section 4.2: `filename` makes the part a file; RFC 2046 section 5.1.1: its bytes
    // are those from the blank line to the boundary line, with no line end of their own.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"pic\"; filename=\"me.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n--b--";
    let form = multipart("b", body).unwrap();
    let file = File { field: "pic".into(), name: "me.png".into(), content_type: "image/png".into(), bytes: vec![0x89, b'P', b'N', b'G'] };
    assert_eq!(form.files, [file]);
    assert_eq!(form.file("pic").map(|f| f.bytes.len()), Some(4));
    // A file is not a field, and a file is found by its field name only.
    assert_eq!((form.get("pic"), form.file("me.png")), (None, None));
}

#[test]
fn a_file_with_no_content_type_reads_as_octet_stream() {
    // RFC 7578 section 4.4 leaves a part's Content-Type optional; a file of no given type is
    // `application/octet-stream`, and `filename=""` is a name, empty as an empty file input is.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"\"\r\n\r\nab\r\n--b--";
    let form = multipart("b", body).unwrap();
    let file = File { field: "f".into(), name: "".into(), content_type: "application/octet-stream".into(), bytes: b"ab".to_vec() };
    assert_eq!(form.files, [file]);
    assert!(form.fields.is_empty());
    assert_eq!(form.file("f").map(|f| f.name.as_str()), Some(""));
}

#[test]
fn a_part_with_a_content_type_and_no_filename_is_still_a_field() {
    // The type alone does not make a file: `filename` does.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\nContent-Type: text/plain\r\n\r\n1\r\n--b--";
    let form = multipart("b", body).unwrap();
    assert_eq!(form.fields, pairs(&[("x", "1")]));
    assert!(form.files.is_empty());
}

#[test]
fn a_part_head_may_hold_other_lines_and_a_bare_name() {
    // RFC 2045 section 3 puts any number of `field: value` lines in a head; only Content-Disposition
    // and Content-Type are read, in any case, and a value may go bare (section 5.1's token form).
    let body = b"--b\r\nX-Note: ignore me\r\ncontent-disposition: FORM-DATA; name=x; filename=y.txt\r\ncontent-type: text/plain\r\n\r\nhi\r\n--b--";
    let form = multipart("b", body).unwrap();
    let file = File { field: "x".into(), name: "y.txt".into(), content_type: "text/plain".into(), bytes: b"hi".to_vec() };
    assert_eq!(form.files, [file]);
    assert_eq!(form.get("x"), None);
}

#[test]
fn a_part_reads_every_byte_up_to_its_boundary_line() {
    // RFC 2046 section 5.1.1: only `CRLF--b` starts a boundary line, so `--b` not after a CRLF is content.
    let content = "one\r\ntwo\r\n--\r\nthree--b";
    let body = format!("--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n{content}\r\n--b--");
    assert_eq!(multipart("b", body.as_bytes()), Ok(Form::new().with("x", content)));
    // The content's own last line end is content, not the boundary's.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\na\r\n\r\n--b--";
    assert_eq!(multipart("b", body), Ok(Form::new().with("x", "a\r\n")));
}

#[test]
fn a_boundary_line_in_the_content_ends_the_part() {
    // `CRLF--b` followed by anything is a boundary line, and RFC 2046 section 5.1.1 allows only a
    // line end or the closing `--` after it, so a writer picks a boundary its content does not hold.
    let near = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nA\r\n--bX\r\n--b--";
    assert_eq!(multipart("b", near), Err(BadForm("a boundary not followed by a line end")));
    // A whole boundary line in the content starts a new part there, and what follows is a head
    // that never ends.
    let inside = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nA\r\n--b\r\nB\r\n--b--";
    assert_eq!(multipart("b", inside), Err(BadForm("a part with no end to its head")));
}

#[test]
fn a_preamble_and_an_epilogue_are_ignored() {
    // RFC 2046 section 5.1.1: a preamble before the first boundary line, and an epilogue after the close-delimiter, are no body.
    let body = b"a preamble, to be ignored\r\n--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--b--\r\nand an epilogue";
    assert_eq!(multipart("b", body), Ok(Form::new().with("x", "1")));
    // The close-delimiter ends the parts whatever follows it, even a part.
    let body = b"--b--\r\n--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--b--";
    assert_eq!(multipart("b", body), Ok(Form::new()));
}

#[test]
fn blanks_and_tabs_after_a_boundary_line_are_taken() {
    // RFC 2046 section 5.1.1: `dash-boundary transport-padding CRLF`, and padding after the
    // close-delimiter; padding may not go between the boundary and the `--` that closes it.
    let body = b"--b \t\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--b-- \t\r\n";
    assert_eq!(multipart("b", body), Ok(Form::new().with("x", "1")));
    assert_eq!(multipart("b", b"--b\t \t--\r\n"), Err(BadForm("a boundary not followed by a line end")));
}

#[test]
fn fields_and_files_keep_their_own_order() {
    // `Form` keeps the fields in one list and the files in another, each in the order sent, so a
    // file between two fields leaves them adjacent.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"n\"\r\n\r\nB\r\n--b\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n2\r\n--b--";
    let want = Form::new().with("a", "1").with("b", "2").with_file("f", "n", "application/octet-stream", b"B");
    assert_eq!(multipart("b", body), Ok(want.clone()));
    assert_eq!(want.get("b"), Some("2"));
}

#[test]
fn a_multipart_body_needs_a_boundary_of_one_to_seventy_bytes() {
    // RFC 2046 section 5.1.1: a boundary is 1 to 70 characters.
    let why = BadForm("multipart without a boundary of 1 to 70 characters");
    assert_eq!(Form::read(MULTIPART, b""), Err(why));
    assert_eq!(Form::read(&format!("{MULTIPART}; boundary="), b"--"), Err(why));
    assert_eq!(Form::read(&format!("{MULTIPART}; charset=utf-8"), b"--"), Err(why));
    assert_eq!(multipart(&"b".repeat(71), b""), Err(why));
    // Seventy bytes is the longest boundary, and it reads with a body of its own.
    let seventy = "b".repeat(70);
    let body = format!("--{seventy}\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--{seventy}--");
    assert_eq!(multipart(&seventy, body.as_bytes()), Ok(Form::new().with("x", "1")));
    // A quoted boundary counts without its quotes, and may hold `;` and blanks.
    let quoted = format!("{MULTIPART}; charset=utf-8; boundary=\"a;b c\"");
    let body = b"--a;b c\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--a;b c--";
    assert_eq!(Form::read(&quoted, body), Ok(Form::new().with("x", "1")));
}

#[test]
fn a_body_with_no_boundary_line_is_refused() {
    assert_eq!(multipart("b", b""), Err(BadForm("no boundary in the body")));
    assert_eq!(multipart("b", b"a body with no boundary at all"), Err(BadForm("no boundary in the body")));
    // The CRLF is part of a boundary line, so `x--b` opens no part, and another name's boundary
    // is another boundary.
    assert_eq!(multipart("b", b"x--b"), Err(BadForm("no boundary in the body")));
    assert_eq!(multipart("b", b"c\r\n--cc\r\n"), Err(BadForm("no boundary in the body")));
}

#[test]
fn a_boundary_not_followed_by_a_line_end_is_refused() {
    // RFC 2046 section 5.1.1: after the boundary comes padding and a CRLF, not any other byte,
    // and a bare LF is not the CRLF of the line end.
    assert_eq!(multipart("b", b"--bX\r\n--b--"), Err(BadForm("a boundary not followed by a line end")));
    assert_eq!(multipart("b", b"--b\n--b--"), Err(BadForm("a boundary not followed by a line end")));
    assert_eq!(multipart("b", b"--b"), Err(BadForm("a boundary not followed by a line end")));
    assert_eq!(multipart("b", b"--b--"), Ok(Form::new()));
}

#[test]
fn a_part_whose_head_never_ends_is_refused() {
    // RFC 2046 section 5.1.1: a blank line ends the head, so a body without one has a part whose head runs to the end.
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n"), Err(BadForm("a part with no end to its head")));
    assert_eq!(multipart("b", b"--b\r\n\r\n--b--"), Err(BadForm("a part with no end to its head")));
}

#[test]
fn a_part_whose_boundary_never_comes_is_refused() {
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1"), Err(BadForm("a part with no closing boundary")));
    // The CRLF before a boundary line belongs to it (RFC 2046 section 5.1.1), so a content that
    // runs into the close-delimiter has no boundary line.
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1--b--"), Err(BadForm("a part with no closing boundary")));
}

#[test]
fn a_part_head_that_is_not_utf8_is_refused() {
    // RFC 2045 section 3: a head is text, so a name with a byte that is not UTF-8 makes the head
    // unreadable, while a file's bytes need not be text.
    let body = b"--b\r\nContent-Disposition: form-data; name=\"\xff\"\r\n\r\n1\r\n--b--";
    assert_eq!(multipart("b", body), Err(BadForm("a part head not in UTF-8")));
    let body = b"--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"n\"\r\n\r\n\xff\r\n--b--";
    assert_eq!(multipart("b", body).map(|f| f.files.len()), Ok(1));
}

#[test]
fn a_head_line_without_a_colon_is_refused() {
    // RFC 2045 section 3: every head line is `field: value`.
    assert_eq!(multipart("b", b"--b\r\nno colon here\r\n\r\nv\r\n--b--"), Err(BadForm("a part head line with no colon")));
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\nX-Note\r\n\r\nv\r\n--b--"), Err(BadForm("a part head line with no colon")));
}

#[test]
fn a_part_that_is_not_form_data_is_refused() {
    // RFC 7578 section 4.2: the disposition type is `form-data`.
    let body = b"--b\r\nContent-Disposition: attachment; name=\"x\"; filename=\"a.txt\"\r\n\r\nhi\r\n--b--";
    assert_eq!(multipart("b", body), Err(BadForm("a part that is not form-data")));
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nhi\r\n--b--"), Ok(Form::new().with("x", "hi")));
}

#[test]
fn a_part_with_no_content_disposition_is_refused() {
    assert_eq!(multipart("b", b"--b\r\nContent-Type: text/plain\r\n\r\nhi\r\n--b--"), Err(BadForm("a part with no Content-Disposition")));
}

#[test]
fn a_part_with_no_name_is_refused() {
    // RFC 7578 section 4.2: every part names the field it holds, so a part without one is refused,
    // whether it is a file or not.
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data\r\n\r\n1\r\n--b--"), Err(BadForm("a part with no name")));
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: form-data; filename=\"f\"\r\n\r\n1\r\n--b--"), Err(BadForm("a part with no name")));
    // With a name, in any case, it reads.
    assert_eq!(multipart("b", b"--b\r\nContent-Disposition: FORM-DATA; NAME=\"x\"\r\n\r\n1\r\n--b--"), Ok(Form::new().with("x", "1")));
}

#[test]
fn a_field_whose_content_is_not_utf8_is_refused() {
    // A field is text, so its content must be UTF-8, while a file's bytes need not be.
    let one = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n\xff\r\n--b--";
    assert_eq!(multipart("b", one), Err(BadForm("a field not in UTF-8")));
    let second = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n\xc3\r\n--b--";
    assert_eq!(multipart("b", second), Err(BadForm("a field not in UTF-8")));
}

#[test]
fn a_field_is_written_as_one_part_of_rfc_7578() {
    // RFC 7578 section 4.2 (the `Content-Disposition: form-data` with its name) and RFC 2046 section
    // 5.1.1 (the boundary lines, the blank line, the close-delimiter). The boundary is the smallest
    // number no content holds, as `rattle-form-` and 16 lower-case hex digits.
    let (content_type, body) = Form::new().with("a", "1").to_multipart();
    assert_eq!(content_type, "multipart/form-data; boundary=rattle-form-0000000000000000");
    let want = "--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--rattle-form-0000000000000000--\r\n";
    assert_eq!(String::from_utf8(body).unwrap(), want);
}

#[test]
fn every_field_is_written_before_every_file() {
    // `to_multipart` writes its fields in one loop and then its files, so a file added before a
    // field comes after it in the body, and the form read back is the form written.
    let form = Form::new().with_file("f", "n.bin", "image/png", b"\x01\x02").with("a", "1");
    let (content_type, body) = form.to_multipart();
    assert_eq!(content_type, "multipart/form-data; boundary=rattle-form-0000000000000000");
    let want = concat!(
        "--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n",
        "--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"f\"; filename=\"n.bin\"\r\nContent-Type: image/png\r\n\r\n\x01\x02\r\n",
        "--rattle-form-0000000000000000--\r\n",
    );
    assert_eq!(String::from_utf8(body).unwrap(), want);
    assert_eq!(Form::read(&content_type, want.as_bytes()), Ok(form));
}

#[test]
fn a_quote_or_a_line_end_in_a_name_is_written_as_a_percent_pair() {
    // A `"` would end the name and a CR or LF the head, so they are written `%22`, `%0D` and `%0A`,
    // as browsers write them and `unescape` reads them. Every other byte of a name goes in as it is:
    // space, `&`, `=`, `%`, `+` and a character outside ASCII included.
    let (content_type, body) = Form::new().with("a\"b\r\nc", "").to_multipart();
    let want = concat!(
        "--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"a%22b%0D%0Ac\"\r\n\r\n\r\n",
        "--rattle-form-0000000000000000--\r\n",
    );
    assert_eq!(String::from_utf8(body).unwrap(), want);
    assert_eq!(Form::read(&content_type, want.as_bytes()), Ok(Form::new().with("a\"b\r\nc", "")));
    let odd = "a b&c=d%e+f ☃";
    let (_, body) = Form::new().with(odd, "x y&z=1%2B+2").to_multipart();
    let want = format!("--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"{odd}\"\r\n\r\nx y&z=1%2B+2\r\n--rattle-form-0000000000000000--\r\n");
    assert_eq!(String::from_utf8(body).unwrap(), want);
    // The escape is not injective: a name holding the text `%22` reads back as a quote, which is
    // what a browser sends for one too.
    let (content_type, body) = Form::new().with("x%22y", "1").to_multipart();
    assert_eq!(Form::read(&content_type, &body), Ok(Form::new().with("x\"y", "1")));
}

#[test]
fn a_line_end_in_a_files_content_type_becomes_a_blank() {
    // A line end in a head value would add a head line, so each is written as one space (form.rs).
    let (_, body) = Form::new().with_file("f", "n", "text/plain\r\nx: 1", b"").to_multipart();
    let want = concat!(
        "--rattle-form-0000000000000000\r\nContent-Disposition: form-data; name=\"f\"; filename=\"n\"\r\nContent-Type: text/plain  x: 1\r\n\r\n\r\n",
        "--rattle-form-0000000000000000--\r\n",
    );
    assert_eq!(String::from_utf8(body).unwrap(), want);
}

#[test]
fn the_boundary_is_the_smallest_number_no_content_holds() {
    // `form.rs`, `boundary`: the 28-byte windows of `rattle-form-` and 16 lower-case hex digits in
    // the names, the values, and the files' bytes, names and fields.
    let cases = [
        ("a", "1", "0000000000000000"),                                                       // no window at all
        ("x", "rattle-form-0000000000000000", "0000000000000001"),                             // 0 is taken
        ("x", "rattle-form-0000000000000000rattle-form-0000000000000001", "0000000000000002"), // 0 and 1 are
        ("rattle-form-0000000000000000", "v", "0000000000000001"),                             // the name counts
        ("x", "RATTLE-FORM-0000000000000000", "0000000000000000"),                             // upper case is other text
        ("x", "rattle-form-000000000000000g", "0000000000000000"),                             // `g` is no hex digit
        ("x", "rattle-form-000000000000000", "0000000000000000"),                              // 27 bytes: too short
        ("x", "rattle-form-00000000000000000", "0000000000000001"),                            // its first 16 digits are 0
        ("x", "a rattle-form-000000000000000a b", "0000000000000000"),                         // 0xa is taken, 0 is not
        ("x", "rattle-form-ffffffffffffffff", "0000000000000000"),                             // the largest is taken
    ];
    for (name, value, free) in cases {
        let (content_type, _) = Form::new().with(name, value).to_multipart();
        assert_eq!(digits(&content_type), free, "{name}={value}");
    }
    // A file's name, its field and its bytes count too; its content type does not, a line end in
    // one being written as a blank (see above).
    for form in [
        Form::new().with_file("f", "rattle-form-0000000000000000", "t", b"x"),
        Form::new().with_file("rattle-form-0000000000000000", "n", "t", b"x"),
        Form::new().with_file("f", "n", "t", b"rattle-form-0000000000000000"),
    ] {
        assert_eq!(digits(&form.to_multipart().0), "0000000000000001");
    }
    assert_eq!(digits(&Form::new().with_file("f", "n", "rattle-form-0000000000000000", b"x").to_multipart().0), "0000000000000000");
}

/// Whether fields of a cut body could be the whole body's: WHATWG URL Standard pairs split on `&`,
/// so a cut leaves every pair before the last one whole, and the last is the whole pair cut in its
/// name — or, once its name is whole, in its value. A pair cut inside its name has no `=` yet, so
/// its value is empty.
fn cut_fits(whole: &[(String, String)], cut: &[(String, String)]) -> bool {
    let done = cut.len().saturating_sub(1);
    if cut.len() > whole.len() || cut[..done] != whole[..done] {
        return false;
    }
    let Some((name, value)) = cut.last() else { return true };
    let (whole_name, whole_value) = &whole[done];
    whole_name.starts_with(name.as_str()) && if name.len() == whole_name.len() { whole_value.starts_with(value.as_str()) } else { value.is_empty() }
}

#[test]
fn a_urlencoded_body_cut_at_every_position_is_a_prefix_of_it() {
    // Hand-computed for `a=1&b=2` first, then every cut of four bodies.
    assert_eq!(urlencoded(b"a="), Ok(Form::new().with("a", "")));
    assert_eq!(urlencoded(b"a=1&"), Ok(Form::new().with("a", "1")));
    assert_eq!(urlencoded(b"a=1&b"), Ok(Form::new().with("a", "1").with("b", "")));
    assert_eq!(urlencoded(b"a=1&b="), Ok(Form::new().with("a", "1").with("b", "")));
    for body in ["a=1&b=2", "name=Zo%C3%AB+%22Z%22&tag=rust&tag=web", "v=a=b&w=", "=f&e=%41%42&%E2%98%83=x"] {
        let whole = urlencoded(body.as_bytes()).unwrap();
        for end in 0..=body.len() {
            match urlencoded(&body.as_bytes()[..end]) {
                Ok(form) => {
                    assert!(cut_fits(&whole.fields, &form.fields), "{body:?} cut at {end}: {:?}", form.fields);
                    assert!(form.files.is_empty(), "{body:?} cut at {end}");
                }
                // Every byte of these bodies is ASCII, so the only failure is half a percent pair
                // or half a character of one.
                Err(BadForm(why)) => assert_eq!(why, "a bad percent escape", "{body:?} cut at {end}"),
            }
        }
    }
}

#[test]
fn a_multipart_body_cut_at_every_position_never_reads_another_form() {
    // RFC 2046 section 5.1.1: a part runs to a boundary line and the body to the close-delimiter, so
    // a cut leaves a boundary with no line end, a head with no end or a part with no boundary.
    let one: &[u8] = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\n1\r\n--b--";
    let two: &[u8] = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"n\"\r\nContent-Type: image/png\r\n\r\n\x00\x01\r\n--b--\r\n";
    let whole_one = Form::new().with("x", "1");
    let whole_two = Form::new().with("a", "1").with_file("f", "n", "image/png", b"\x00\x01");
    assert_eq!(multipart("b", one), Ok(whole_one.clone()));
    assert_eq!(multipart("b", two), Ok(whole_two.clone()));
    for (body, whole) in [(one, &whole_one), (two, &whole_two)] {
        for end in 0..body.len() {
            match multipart("b", &body[..end]) {
                Ok(form) => assert_eq!(&form, whole, "cut at {end} read another form"),
                Err(BadForm(why)) => {
                    let read = ["no boundary in the body", "a boundary not followed by a line end", "a part with no end to its head", "a part with no closing boundary"];
                    assert!(read.contains(&why), "cut at {end}: {why}");
                }
            }
        }
    }
    // One byte short of the first body, the closing boundary has no line end.
    assert_eq!(multipart("b", &one[..one.len() - 1]), Err(BadForm("a boundary not followed by a line end")));
    // The CRLF after the close-delimiter opens the epilogue, so it may go.
    assert_eq!(multipart("b", &two[..two.len() - 1]), Ok(whole_two));
}
