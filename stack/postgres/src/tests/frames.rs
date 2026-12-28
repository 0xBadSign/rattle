//! The frames as bytes: what `frontend` writes and what `message` reads, one message at a time. Every expected
//! byte is worked out by hand from "Message Formats" in the PostgreSQL docs, protocol 3.0: one type byte, an
//! `Int32` length that counts itself but not the type byte, then the body, all in network order (big-endian).
//!
//! `tests.rs` decodes every message type once and pins one `query` of four parameters, `tests/secure.rs` pins
//! `ssl_request` and `tests.rs` pins `terminate`, so none of those is repeated. New here: the length and the count
//! of each frame for the no-parameter and one-parameter cases, an empty value beside a NULL one, the most
//! parameters the count field holds, a non-ASCII name counted in bytes, no format code at all, each error text, a
//! body of exactly the limit, and every way of cutting a message in two or three.

use super::{error_body, frame, split_frames};
use crate::copy::copy_data;
use crate::error::{Error, ServerError};
use crate::frontend;
use crate::message::{decode_body, Backend, Column, Decoder, TxStatus};
use crate::row::Row;

/// A NUL-terminated name, value or tag: every text field of the protocol ends with a NUL.
fn z(text: &str) -> Vec<u8> {
    let mut out = text.as_bytes().to_vec();
    out.push(0);
    out
}

/// One `RowDescription` field: the name, the table OID, the column number, the type OID, the type size (a
/// variable length is -1), the type modifier and the format code — 18 fixed bytes and the name.
fn field(name: &str, column: i16, type_oid: u32, size: i16, modifier: i32) -> Vec<u8> {
    let mut out = z(name);
    out.extend_from_slice(&[0, 0, 0, 10]); // the table OID
    out.extend_from_slice(&column.to_be_bytes());
    out.extend_from_slice(&type_oid.to_be_bytes());
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(&modifier.to_be_bytes());
    out.extend_from_slice(&[0, 0]); // the format code: text
    out
}

/// A `RowDescription` body of `id int4` (of table 10, column 1, 4 bytes) and `name text` (no table, a system
/// column -1, of variable length -1, no modifier): `Int16` count, then the fields.
fn row_description_body() -> Vec<u8> {
    let mut body = vec![0u8, 2];
    body.extend(field("id", 1, 23, 4, -1));
    body.extend(field("name", -1, 25, -1, -1));
    body
}

/// Reads `bytes` fed in the pieces that `cuts` delimit, in order, then the rest in one last feed: every whole
/// message, or the first error.
fn read_in_pieces(bytes: &[u8], cuts: &[usize]) -> Result<Vec<Backend>, Error> {
    let mut decoder = Decoder::new(1 << 20);
    let mut out = Vec::new();
    let mut at = 0;
    for &cut in cuts {
        decoder.feed(&bytes[at..cut]);
        at = cut;
        while let Some(message) = decoder.next_message()? {
            out.push(message);
        }
    }
    decoder.feed(&bytes[at..]);
    while let Some(message) = decoder.next_message()? {
        out.push(message);
    }
    Ok(out)
}

// ---- what we send ----

#[test]
fn a_query_with_no_parameters_is_parse_bind_describe_execute_and_sync() {
    // Parse 'P': length 16 = 4 + the unnamed statement's NUL + "SELECT 1" with its NUL + 2 bytes of "no types".
    // Bind 'B': length 12 = 4 + portal NUL + statement NUL + no format codes + 0 parameters + no result formats.
    // Describe 'D': length 6 = 4 + 'P' (a portal) + its NUL. Execute 'E': length 9 = 4 + portal NUL + no limit.
    // Sync 'S': length 4, no body. 52 bytes in all.
    let expected: Vec<u8> = vec![
        b'P', 0, 0, 0, 16, 0, b'S', b'E', b'L', b'E', b'C', b'T', b' ', b'1', 0, 0, 0, //
        b'B', 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, //
        b'D', 0, 0, 0, 6, b'P', 0, //
        b'E', 0, 0, 0, 9, 0, 0, 0, 0, 0, //
        b'S', 0, 0, 0, 4,
    ];
    assert_eq!(expected.len(), 52);
    assert_eq!(frontend::query("SELECT 1", &[]).unwrap(), expected);
}

#[test]
fn a_bind_says_a_zero_length_value_and_a_null_one_differently() {
    let sql = "SELECT $1::text, $2::int";
    assert_eq!(sql.len(), 24);
    let frames = split_frames(&frontend::query(sql, &[Some(String::new()), None]).unwrap());
    assert_eq!(frames.len(), 5);
    // Parse: 28 of body (the statement's NUL, the 24 bytes of SQL and its NUL, then the 2 bytes of an empty list).
    assert_eq!(frames[0].0, b'P');
    assert_eq!(frames[0].1.len(), 28);
    assert_eq!(&frames[0].1[1..25], sql.as_bytes());
    // Bind: portal, statement, no format codes, a count of 2, then length 0 with no bytes for the empty value
    // and -1 with no bytes for the NULL, then no result format codes: 16 bytes of body.
    assert_eq!(frames[1].0, b'B');
    assert_eq!(frames[1].1, vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0]);
}

#[test]
fn a_length_counts_bytes_and_not_characters() {
    let sql = "SELECT 'é'";
    let value = "héllo";
    let frames = split_frames(&frontend::query(sql, &[Some(value.to_string())]).unwrap());
    // The SQL is 11 bytes ("SELECT " is 7, then the quote, the two of "é" and the closing quote): with its NUL
    // and 2 more that is 15 of body, so the length says 19; a character count would say 18.
    assert_eq!(frames[0].1, vec![0, b'S', b'E', b'L', b'E', b'C', b'T', b' ', b'\'', 0xc3, 0xa9, b'\'', 0, 0, 0]);
    // "héllo" is 6 bytes, so its length field says 6 and 6 bytes follow it.
    assert_eq!(frames[1].1, vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 6, b'h', 0xc3, 0xa9, b'l', b'l', b'o', 0, 0]);
    // The headers agree: a Parse of 1 + 19 bytes.
    let bytes = frontend::query(sql, &[Some(value.to_string())]).unwrap();
    assert_eq!(&bytes[..5], &[b'P', 0, 0, 0, 19][..]);
    assert_eq!(&bytes[20..25], &[b'B', 0, 0, 0, 22][..], "a Bind of 1 + 22 bytes: 4 of length, then 18 of body");
    assert_eq!(frames[1].1.len(), 18);
}

#[test]
fn every_value_is_text_because_no_format_code_is_given() {
    // A binary value cannot be written at all: the parameters are `Option<String>`, and Bind gives no format
    // codes, which the docs read as text for every value and every result column.
    let frames = split_frames(&frontend::query("SELECT $1", &[Some("7".to_string())]).unwrap());
    let bind = &frames[1].1;
    assert_eq!(bind.len(), 13);
    assert_eq!(&bind[..6], &[0u8, 0, 0, 0, 0, 1][..]);
    // Then the value's length (1) and the value itself: 0x37 is "7", which every encoding of text agrees on.
    assert_eq!(&bind[6..11], &[0u8, 0, 0, 1, b'7'][..]);
    // And no result format codes: the last two bytes.
    assert_eq!(&bind[bind.len() - 2..], &[0u8, 0][..]);
}

#[test]
fn a_start_up_body_is_the_version_then_name_and_value_pairs_ended_by_a_nul() {
    // No type byte. No parameters: 9 = 4 + version 3.0 (0x00030000) + the one NUL that ends the list.
    assert_eq!(frontend::startup(&[]).unwrap(), vec![0, 0, 0, 9, 0, 3, 0, 0, 0]);
    // One empty value: 15 = 4 + 4 of version + "user" and its NUL (5) + the value's NUL + the end NUL.
    assert_eq!(frontend::startup(&[("user", "")]).unwrap(), vec![0, 0, 0, 15, 0, 3, 0, 0, b'u', b's', b'e', b'r', 0, 0, 0]);
    // A value outside ASCII is its UTF-8 bytes: "é" is two, so 4 + 4 + "user" and its NUL (5) + the value and
    // its NUL (3) + the end NUL is a length of 17; a character count would say 16.
    assert_eq!(frontend::startup(&[("user", "é")]).unwrap(), vec![0, 0, 0, 17, 0, 3, 0, 0, b'u', b's', b'e', b'r', 0, 0xc3, 0xa9, 0, 0]);
}

#[test]
fn a_start_up_name_or_value_with_a_nul_is_refused() {
    assert_eq!(frontend::startup(&[("us\0er", "a")]), Err(Error::BadRequest("a start-up name has a NUL byte")));
    assert_eq!(frontend::startup(&[("user", "a\0b")]), Err(Error::BadRequest("a start-up value has a NUL byte")));
}

#[test]
fn the_count_field_holds_the_most_parameters_a_statement_takes() {
    // Int16 counts the parameters, so 32767 is the most, and 0x7fff is how it is written.
    assert_eq!(frontend::MAX_PARAMS, 32767);
    let most: Vec<Option<String>> = vec![None; frontend::MAX_PARAMS];
    let frames = split_frames(&frontend::query("SELECT 1", &most).unwrap());
    let bind = &frames[1].1;
    assert_eq!(&bind[4..6], &[0x7f, 0xff][..], "the parameter count");
    assert_eq!(bind.len(), 131_076); // 1 + 1 + 2 + 2 + 4 * 32767 + 2
    assert!(bind[6..bind.len() - 2].iter().all(|&b| b == 0xff), "every parameter is NULL");
    assert_eq!(&bind[bind.len() - 2..], &[0u8, 0][..]);
    // One more than the field can count is refused before anything is written.
    let too_many: Vec<Option<String>> = vec![None; frontend::MAX_PARAMS + 1];
    assert_eq!(frontend::query("SELECT 1", &too_many), Err(Error::BadRequest("too many parameters")));
}

#[test]
fn sql_with_a_nul_byte_is_refused_with_the_reason() {
    assert_eq!(frontend::query("SELECT 1\0; DROP TABLE t", &[]), Err(Error::BadRequest("the SQL has a NUL byte")));
}

#[test]
fn a_sasl_message_with_no_data_says_a_length_of_zero() {
    // SASLInitialResponse: 'p', length 22 = 4 + "SCRAM-SHA-256" and its NUL (14) + a data length of 0 (4).
    let mut expected: Vec<u8> = vec![b'p', 0, 0, 0, 22];
    expected.extend(z("SCRAM-SHA-256"));
    expected.extend_from_slice(&[0, 0, 0, 0]);
    assert_eq!(expected.len(), 23);
    assert_eq!(frontend::sasl_initial("SCRAM-SHA-256", b"").unwrap(), expected);
    // SASLResponse with no data is only its header.
    assert_eq!(frontend::sasl_response(b"").unwrap(), vec![b'p', 0, 0, 0, 4]);
}

// ---- what the server sends ----

#[test]
fn a_message_of_no_columns_names_none_and_holds_no_value() {
    // Int16 zero and nothing after it, for a description and for a row alike.
    assert_eq!(decode_body(b'T', &[0, 0]), Ok(Backend::RowDescription(Vec::new())));
    let Ok(Backend::DataRow(row)) = decode_body(b'D', &[0, 0]) else { panic!("an empty row") };
    assert_eq!(row.len(), 0);
    assert!(row.is_empty());
    assert_eq!(row.get(0), Err(Error::NoColumn(0)));
}

#[test]
fn a_row_description_reads_the_type_oid_and_not_the_type_size() {
    let body = row_description_body();
    assert_eq!(body.len(), 46); // 2 of count, 21 for "id", 23 for "name"
    assert_eq!(
        decode_body(b'T', &body),
        Ok(Backend::RowDescription(vec![Column { name: "id".into(), type_oid: 23 }, Column { name: "name".into(), type_oid: 25 }]))
    );
}

#[test]
fn a_row_is_read_as_it_was_by_the_code_that_cut_each_value_out() {
    // Int16 four columns, then -1 (NULL, no bytes), 0 (an empty value, no bytes), 3 and 2 with their bytes:
    // 2 + 4 * 4 + 5 = 23 of body.
    let body: Vec<u8> = vec![0, 4, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 3, b'a', 0, b'b', 0, 0, 0, 2, 0xc3, 0xa9];
    assert_eq!(body.len(), 23);
    let Ok(Backend::DataRow(row)) = decode_body(b'D', &body) else { panic!("a row of four") };
    assert_eq!(row.len(), 4);
    assert_eq!(row.get(0), Ok(None));
    assert_eq!(row.get(1), Ok(Some(&b""[..])));
    assert_eq!(row.get(2), Ok(Some(&b"a\0b"[..])));
    assert_eq!(row.get(3), Ok(Some(&[0xc3u8, 0xa9][..])));
    assert_eq!(row.get_text(3), Ok(Some("é")));
    assert_eq!(row.get(4), Err(Error::NoColumn(4)));
    // The five bytes the values take, and not the four cells they came in.
    assert_eq!(row.size(), 5);
    // A length the cutting out cannot have: -2 is refused there, before any value is copied.
    assert_eq!(decode_body(b'D', &[0, 1, 0xff, 0xff, 0xff, 0xfe]), Err(Error::Protocol("a negative value length")));
}

#[test]
fn a_negative_value_length_other_than_minus_one_is_refused_as_before() {
    // -1 is NULL; every other negative length is no value, and is refused rather than read as a huge one.
    assert_eq!(decode_body(b'D', &[0, 1, 0xff, 0xff, 0xff, 0xfe]), Err(Error::Protocol("a negative value length")));
    assert_eq!(decode_body(b'D', &[0, 1, 0xff, 0xff, 0xff, 0xfd]), Err(Error::Protocol("a negative value length")));
    assert_eq!(decode_body(b'D', &[0, 1, 0x80, 0, 0, 0]), Err(Error::Protocol("a negative value length")));
    // -1 is the NULL: no bytes follow it.
    let Ok(Backend::DataRow(row)) = decode_body(b'D', &[0, 1, 0xff, 0xff, 0xff, 0xff]) else { panic!("a NULL") };
    assert_eq!(row.get(0), Ok(None));
}

#[test]
fn an_error_response_with_no_fields_is_empty_and_not_fatal() {
    // One NUL: no field at all, so every text of the error is empty and there is no SQLSTATE either.
    let decoded = decode_body(b'E', &[0]);
    assert_eq!(decoded, Ok(Backend::Error(ServerError::default())));
    let Ok(Backend::Error(error)) = decoded else { panic!("an error response") };
    assert!(error.severity.is_empty() && error.sqlstate.is_empty() && error.message.is_empty());
    assert_eq!((&error.detail, &error.hint, error.position), (&None, &None, None));
    assert!(!error.is_fatal());
}

#[test]
fn an_error_response_reads_its_fields_in_any_order_and_skips_an_unknown_one() {
    // The docs do not fix the order of the fields, and a field this client does not know is ignored.
    let body = error_body(&[(b'M', "boom"), (b'X', "ignored"), (b'C', "XX000"), (b'S', "ERROR"), (b'D', "the detail"), (b'H', "the hint"), (b'P', "3")]);
    let expected = ServerError { severity: "ERROR".into(), sqlstate: "XX000".into(), message: "boom".into(), detail: Some("the detail".into()), hint: Some("the hint".into()), position: Some(3) };
    assert_eq!(decode_body(b'E', &body), Ok(Backend::Error(expected)));
}

#[test]
fn the_localized_severity_is_used_only_when_it_is_not_empty() {
    // 'V' is the non-localized severity; without it the localized 'S' is shown, as a German server needs.
    assert_eq!(decode_body(b'E', &error_body(&[(b'S', "FEHLER"), (b'C', "42601"), (b'M', "x")])), Ok(Backend::Error(ServerError { severity: "FEHLER".into(), sqlstate: "42601".into(), message: "x".into(), ..ServerError::default() })));
    // An empty 'V' is not a severity at all.
    assert_eq!(decode_body(b'E', &error_body(&[(b'S', "FEHLER"), (b'V', ""), (b'M', "x")])), Ok(Backend::Error(ServerError { severity: "FEHLER".into(), message: "x".into(), ..ServerError::default() })));
}

#[test]
fn a_notice_is_a_notice_even_when_its_severity_is_fatal() {
    // The message type decides the variant, not the text.
    let body = error_body(&[(b'S', "FATAL"), (b'C', "57P01"), (b'M', "shutting down")]);
    let Ok(Backend::Notice(notice)) = decode_body(b'N', &body) else { panic!("a notice") };
    assert_eq!((notice.severity.as_str(), notice.sqlstate.as_str()), ("FATAL", "57P01"));
    assert!(notice.is_fatal());
    // The same fields under 'E' are an error, and PANIC is fatal too.
    let Ok(Backend::Error(error)) = decode_body(b'E', &error_body(&[(b'S', "PANIC"), (b'M', "x")])) else { panic!("an error") };
    assert!(error.is_fatal());
}

#[test]
fn a_position_that_is_not_a_number_is_left_out() {
    let with = |position: &str| decode_body(b'E', &error_body(&[(b'M', "m"), (b'P', position)]));
    assert_eq!(with("0"), Ok(Backend::Error(ServerError { message: "m".into(), position: Some(0), ..ServerError::default() })));
    assert_eq!(with("4294967295"), Ok(Backend::Error(ServerError { message: "m".into(), position: Some(u32::MAX), ..ServerError::default() })));
    // Past u32, negative, or not a number at all: no position.
    for bad in ["4294967296", "-3", "12a", "", " 7"] {
        assert_eq!(with(bad), Ok(Backend::Error(ServerError { message: "m".into(), ..ServerError::default() })), "{bad:?}");
    }
}

#[test]
fn a_parameter_status_keeps_a_long_value_whole() {
    let value = "x".repeat(1000);
    let mut body = z("application_name");
    body.extend(z(&value));
    assert_eq!(body.len(), 1018); // "application_name" is 16 and its NUL, then 1000 and its NUL
    assert_eq!(decode_body(b'S', &body), Ok(Backend::ParameterStatus { name: "application_name".into(), value: value.clone() }));
    // A value outside ASCII is read as UTF-8, not as its bytes.
    let mut body = z("TimeZone");
    body.extend(z("Europe/Zürich"));
    assert_eq!(decode_body(b'S', &body), Ok(Backend::ParameterStatus { name: "TimeZone".into(), value: "Europe/Zürich".into() }));
}

#[test]
fn a_notification_keeps_its_channel_and_payload_in_utf8() {
    // Int32 pid, then the channel and the payload, each NUL-terminated. The pid is a signed Int32.
    let mut body = i32::MIN.to_be_bytes().to_vec();
    body.extend(z("canal-é"));
    body.extend(z("héllo → wörld"));
    assert_eq!(decode_body(b'A', &body), Ok(Backend::Notification { pid: i32::MIN, channel: "canal-é".into(), payload: "héllo → wörld".into() }));
    // Empty text is still a notification: pid 0 and two NULs after it.
    assert_eq!(decode_body(b'A', &[0u8, 0, 0, 0, 0, 0]), Ok(Backend::Notification { pid: 0, channel: String::new(), payload: String::new() }));
}

#[test]
fn a_backend_key_is_the_pid_and_then_four_raw_bytes() {
    // Int32 pid then the secret key: 0x000004d2 is 1234, and the key stays the four bytes 0, 0, 0, 7.
    assert_eq!(decode_body(b'K', &[0, 0, 4, 0xd2, 0, 0, 0, 7]), Ok(Backend::BackendKeyData { pid: 1234, key: vec![0, 0, 0, 7] }));
    // A pid at the bottom of Int32 keeps its sign, and the key keeps a high bit as a byte.
    assert_eq!(decode_body(b'K', &[0x80, 0, 0, 0, 0x80, 0, 0, 0]), Ok(Backend::BackendKeyData { pid: i32::MIN, key: vec![0x80, 0, 0, 0] }));
}

#[test]
fn an_authentication_request_reads_its_code_and_the_rest() {
    // Code 10 with a single NUL and no mechanism name: an empty list.
    assert_eq!(decode_body(b'R', &[0, 0, 0, 10, 0]), Ok(Backend::AuthSasl(Vec::new())));
    // Code 11 with no data: the rest of the body is the challenge, here nothing.
    assert_eq!(decode_body(b'R', &[0, 0, 0, 11]), Ok(Backend::AuthSaslContinue(Vec::new())));
    // A code this client does not know, a negative one included: whatever trails it is skipped.
    assert_eq!(decode_body(b'R', &[0xff, 0xff, 0xff, 0xff]), Ok(Backend::AuthOther(-1)));
    assert_eq!(decode_body(b'R', &[0, 0, 0, 8, b'd', b'a', b't', b'a']), Ok(Backend::AuthOther(8)));
}

#[test]
fn a_parameter_description_counts_its_type_oids_as_unsigned() {
    assert_eq!(decode_body(b't', &[0, 0]), Ok(Backend::ParameterDescription(Vec::new())));
    // Two OIDs: 23 (int4) and 4000000000, which is over i32::MAX, so a signed read would say -294967296.
    let mut body = 2i16.to_be_bytes().to_vec();
    body.extend_from_slice(&23u32.to_be_bytes());
    body.extend_from_slice(&4_000_000_000u32.to_be_bytes());
    assert_eq!(decode_body(b't', &body), Ok(Backend::ParameterDescription(vec![23, 4_000_000_000])));
}

#[test]
fn a_copy_message_keeps_its_body_byte_for_byte() {
    assert_eq!(decode_body(b'd', b""), Ok(Backend::CopyData(Vec::new())));
    assert_eq!(decode_body(b'd', b"a\0b"), Ok(Backend::CopyData(vec![b'a', 0, b'b'])));
    assert_eq!(decode_body(b'c', b""), Ok(Backend::CopyDone));
    // The copy responses are the format codes as they came; `copy` is the module that reads them.
    assert_eq!(decode_body(b'G', &[]), Ok(Backend::CopyIn(Vec::new())));
    assert_eq!(decode_body(b'H', &[0, 0, 0, 0]), Ok(Backend::CopyOut(vec![0, 0, 0, 0])));
    assert_eq!(decode_body(b'W', &[1, 1, 0]), Ok(Backend::CopyBoth(vec![1, 1, 0])));
}

#[test]
fn a_negotiate_protocol_version_message_ignores_its_body() {
    // We ask for 3.0 and no options, so the newest minor version and the option names are of no use.
    assert_eq!(decode_body(b'v', &[]), Ok(Backend::NegotiateProtocolVersion));
    let mut body = 2i32.to_be_bytes().to_vec();
    body.extend_from_slice(&1i32.to_be_bytes());
    body.extend(z("_pq_.x"));
    assert_eq!(decode_body(b'v', &body), Ok(Backend::NegotiateProtocolVersion));
}

#[test]
fn a_command_tag_may_be_empty() {
    // One NUL and no letters: the tag is the empty string, so `rows_affected` has no count to read.
    assert_eq!(decode_body(b'C', &[0]), Ok(Backend::CommandComplete(String::new())));
}

// ---- the errors ----

#[test]
fn an_unknown_message_type_byte_is_a_protocol_error() {
    // '?' is no message at all; 'P' and 'p' are ours (Parse, password) and no backend message; so are X and 0xff.
    for ty in [b'?', b'P', b'p', b'X', 0u8, 0xff] {
        assert_eq!(decode_body(ty, &[]), Err(Error::Protocol("an unknown message type")), "{}", ty as char);
    }
}

#[test]
fn a_string_without_a_nul_end_is_refused() {
    // CommandComplete's tag, a ParameterStatus name or value, a Notification's channel: no NUL, no string.
    assert_eq!(decode_body(b'C', b"SELECT 1"), Err(Error::Protocol("a string has no end")));
    assert_eq!(decode_body(b'S', b"name"), Err(Error::Protocol("a string has no end")));
    assert_eq!(decode_body(b'S', b"name\0value"), Err(Error::Protocol("a string has no end")));
    assert_eq!(decode_body(b'A', &[0, 0, 0, 1, b'c']), Err(Error::Protocol("a string has no end")));
    // A SASL mechanism list that does not end with the empty name.
    assert_eq!(decode_body(b'R', &[0, 0, 0, 10, b'S', b'C', 0]), Err(Error::Protocol("a string has no end")));
}

#[test]
fn a_string_that_is_not_utf8_is_refused_but_an_errors_text_is_read_lossily() {
    assert_eq!(decode_body(b'C', &[0xff, 0xfe, 0]), Err(Error::Protocol("a string is not UTF-8")));
    assert_eq!(decode_body(b'S', &[0xff, 0, b'v', 0]), Err(Error::Protocol("a string is not UTF-8")));
    // An error that cannot be shown helps nobody, so its fields are read lossily: one replacement per bad byte.
    let Ok(Backend::Error(error)) = decode_body(b'E', &[b'M', 0xff, 0xfe, 0, 0]) else { panic!("an error") };
    assert_eq!(error.message, "\u{fffd}\u{fffd}");
    assert_eq!((error.severity.as_str(), error.sqlstate.as_str()), ("", ""));
}

#[test]
fn a_message_shorter_than_its_fields_is_refused() {
    // Three bytes where a Notification's pid needs four, one where a count needs two.
    assert_eq!(decode_body(b'A', &[0, 0, 0]), Err(Error::Protocol("a message is shorter than its fields")));
    assert_eq!(decode_body(b't', &[0]), Err(Error::Protocol("a message is shorter than its fields")));
    assert_eq!(decode_body(b'T', &[0]), Err(Error::Protocol("a message is shorter than its fields")));
    // A value that claims five bytes with four left.
    assert_eq!(decode_body(b'D', &[0, 1, 0, 0, 0, 5, 1, 2]), Err(Error::Protocol("a message is shorter than its fields")));
}

#[test]
fn a_message_with_bytes_left_over_is_refused() {
    // Every message whose fields do not take the whole body is refused when a byte trails them.
    let cases: Vec<(u8, Vec<u8>)> = vec![
        (b'n', vec![0]), (b's', vec![0]), (b'I', vec![0]), (b'2', vec![0]), (b'3', vec![0]), (b'c', vec![0]),
        (b'C', b"tag\0x".to_vec()), (b'S', b"a\0b\0c".to_vec()), (b'A', vec![0, 0, 0, 1, b'c', 0, b'p', 0, 9]),
        (b't', vec![0, 0, 9]), (b'T', vec![0, 0, 9]), (b'D', vec![0, 0, 9]), (b'E', vec![0, 9]), (b'N', vec![0, 9]),
    ];
    for (ty, body) in cases {
        assert_eq!(decode_body(ty, &body), Err(Error::Protocol("a message has bytes left over")), "{} {body:?}", ty as char);
    }
}

#[test]
fn a_negative_column_count_is_refused() {
    // -1 is 0xffff in Int16, -32768 is 0x8000.
    assert_eq!(decode_body(b'D', &[0xff, 0xff]), Err(Error::Protocol("a negative column count")));
    assert_eq!(decode_body(b'T', &[0xff, 0xff]), Err(Error::Protocol("a negative column count")));
    assert_eq!(decode_body(b'D', &[0x80, 0x00]), Err(Error::Protocol("a negative column count")));
}

#[test]
fn a_bad_parameter_count_is_refused() {
    assert_eq!(decode_body(b't', &[0xff, 0xff]), Err(Error::Protocol("a bad parameter count")));
    // Five parameters need 20 bytes of OIDs and there are four.
    assert_eq!(decode_body(b't', &[0, 5, 0, 0, 0, 23]), Err(Error::Protocol("a bad parameter count")));
}

#[test]
fn a_transaction_status_that_is_not_one_of_the_three_is_refused() {
    // I, T and E are the three; a lower-case letter, a NUL and another byte are not.
    for status in [b'i', b't', b'e', 0u8, b'x'] {
        assert_eq!(decode_body(b'Z', &[status]), Err(Error::Protocol("an unknown transaction status")), "{}", status as char);
    }
}

#[test]
fn a_body_of_exactly_the_limit_passes_and_one_byte_more_is_too_large() {
    // The limit is on the body, which is the length less the four bytes that count it: "ab\0" is three.
    let mut decoder = Decoder::new(3);
    decoder.feed(&frame(b'C', b"ab\0"));
    assert_eq!(decoder.next_message(), Ok(Some(Backend::CommandComplete("ab".into()))));
    let mut decoder = Decoder::new(3);
    decoder.feed(&frame(b'C', b"abc\0"));
    assert_eq!(decoder.next_message(), Err(Error::TooLarge("a message from the server")));
}

#[test]
fn a_later_limit_applies_to_the_messages_after_it() {
    // A signed-in session may send longer messages than the 30,000 bytes it may until then.
    let mut decoder = Decoder::new(2);
    decoder.set_max_message(4);
    decoder.feed(&frame(b'C', b"abc\0"));
    assert_eq!(decoder.next_message(), Ok(Some(Backend::CommandComplete("abc".into()))));
}

// ---- cutting the bytes ----

#[test]
fn a_message_comes_out_only_when_its_last_byte_does() {
    let cases: Vec<(Vec<u8>, Backend)> = vec![
        (frame(b'E', &error_body(&[(b'S', "ERROR"), (b'C', "23505"), (b'M', "duplicate key")])), Backend::Error(ServerError { severity: "ERROR".into(), sqlstate: "23505".into(), message: "duplicate key".into(), ..ServerError::default() })),
        (frame(b'T', &row_description_body()), Backend::RowDescription(vec![Column { name: "id".into(), type_oid: 23 }, Column { name: "name".into(), type_oid: 25 }])),
        (frame(b'S', &[z("server_version"), z("17.2")].concat()), Backend::ParameterStatus { name: "server_version".into(), value: "17.2".into() }),
        (frame(b'A', &[i32::MIN.to_be_bytes().to_vec(), z("chan"), z("hi")].concat()), Backend::Notification { pid: i32::MIN, channel: "chan".into(), payload: "hi".into() }),
        (frame(b'd', b"1\talice\n"), Backend::CopyData(b"1\talice\n".to_vec())),
        (frame(b'Z', &[b'I']), Backend::ReadyForQuery(TxStatus::Idle)),
    ];
    for (bytes, expected) in &cases {
        // Every cut before the last byte: nothing yet, then the whole message.
        for cut in 0..bytes.len() {
            let mut decoder = Decoder::new(1 << 20);
            decoder.feed(&bytes[..cut]);
            assert_eq!(decoder.next_message(), Ok(None), "cut at {cut}: {expected:?}");
            assert_eq!(decoder.has_pending(), cut > 0, "cut at {cut}: {expected:?}");
            decoder.feed(&bytes[cut..]);
            assert_eq!(decoder.next_message(), Ok(Some(expected.clone())), "cut at {cut} shows the wrong message");
            assert_eq!(decoder.next_message(), Ok(None), "cut at {cut} shows a second message");
            assert!(!decoder.has_pending(), "cut at {cut} keeps bytes");
        }
        // Whole, in one feed: the same value, and no byte kept.
        assert_eq!(read_in_pieces(bytes, &[]), Ok(vec![expected.clone()]), "whole: {expected:?}");
    }
}

#[test]
fn ready_for_query_reads_each_of_the_three_statuses_in_any_split() {
    for (byte, status) in [(b'I', TxStatus::Idle), (b'T', TxStatus::InTransaction), (b'E', TxStatus::Failed)] {
        let bytes = frame(b'Z', &[byte]);
        assert_eq!(bytes, vec![b'Z', 0, 0, 0, 5, byte]);
        let whole = vec![Backend::ReadyForQuery(status)];
        assert_eq!(read_in_pieces(&bytes, &[]), Ok(whole.clone()));
        for cut in 0..=bytes.len() {
            assert_eq!(read_in_pieces(&bytes, &[cut]), Ok(whole.clone()), "cut at {cut} of {byte}");
        }
    }
}

#[test]
fn an_answer_reads_the_same_cut_in_two_at_every_position() {
    let mut stream: Vec<u8> = Vec::new();
    stream.extend(frame(b'1', &[]));
    stream.extend(frame(b'2', &[]));
    stream.extend(frame(b'T', &row_description_body()));
    stream.extend(frame(b'D', &[0, 2, 0, 0, 0, 1, b'7', 0xff, 0xff, 0xff, 0xff])); // two columns: "7" and NULL
    stream.extend(frame(b'C', &z("SELECT 1")));
    stream.extend(frame(b'Z', &[b'I']));
    let whole = read_in_pieces(&stream, &[]).unwrap();
    assert_eq!(whole.len(), 6);
    assert_eq!(whole[0], Backend::ParseComplete);
    assert_eq!(whole[1], Backend::BindComplete);
    assert_eq!(whole[4], Backend::CommandComplete("SELECT 1".into()));
    assert_eq!(whole[5], Backend::ReadyForQuery(TxStatus::Idle));
    // The row's two values are "7" and NULL.
    assert_eq!(whole[3], Backend::DataRow(Row::new(vec![Some(b"7".to_vec()), None])));
    for cut in 0..=stream.len() {
        assert_eq!(read_in_pieces(&stream, &[cut]), Ok(whole.clone()), "cut at {cut}");
    }
}

#[test]
fn a_short_message_reads_the_same_cut_in_three() {
    // A ReadyForQuery is 6 bytes and a CommandComplete of one tag 16: 28 and 153 pairs of cuts.
    for bytes in [frame(b'Z', &[b'T']), frame(b'C', &z("INSERT 0 5"))] {
        let whole = read_in_pieces(&bytes, &[]).unwrap();
        assert_eq!(whole.len(), 1);
        for first in 0..=bytes.len() {
            for second in first..=bytes.len() {
                assert_eq!(read_in_pieces(&bytes, &[first, second]), Ok(whole.clone()), "cut at {first} and {second}");
            }
        }
    }
}

#[test]
fn an_error_is_the_same_however_the_bytes_are_cut() {
    let cases: Vec<(Vec<u8>, Error)> = vec![
        (vec![b'?', 0, 0, 0, 4], Error::Protocol("an unknown message type")),
        (vec![b'Z', 0, 0, 0, 3], Error::Protocol("a message length under 4")),
        (frame(b'C', b"no end"), Error::Protocol("a string has no end")),
        (frame(b'C', &[0xf0, 0x9f, 0]), Error::Protocol("a string is not UTF-8")),
        (frame(b'D', &[0, 0, 9]), Error::Protocol("a message has bytes left over")),
    ];
    for (bytes, error) in &cases {
        assert_eq!(read_in_pieces(bytes, &[]), Err(error.clone()), "{bytes:?}");
        for cut in 0..=bytes.len() {
            assert_eq!(read_in_pieces(bytes, &[cut]), Err(error.clone()), "cut at {cut} of {bytes:?}");
        }
    }
}

// ---- what both directions share ----

#[test]
fn copy_data_is_the_message_that_reads_back_as_it_is_written() {
    // 'd' has the same body whichever side sends it (chapter 55), so this is the one message of the kind
    // `frontend` writes that `decode_body` reads back. CopyDone ('c') is the other, pinned in `copy_tests.rs`.
    let data = b"a\0\xc3\xa9";
    let bytes = copy_data(data).unwrap();
    assert_eq!(bytes, vec![b'd', 0, 0, 0, 8, b'a', 0, 0xc3, 0xa9]);
    let mut decoder = Decoder::new(1 << 20);
    decoder.feed(&bytes);
    assert_eq!(decoder.next_message(), Ok(Some(Backend::CopyData(data.to_vec()))));
    assert!(!decoder.has_pending());
    // No data at all: a length of 4 and nothing after it, which reads back as an empty CopyData.
    assert_eq!(copy_data(b"").unwrap(), vec![b'd', 0, 0, 0, 4]);
    let mut decoder = Decoder::new(1 << 20);
    decoder.feed(&copy_data(b"").unwrap());
    assert_eq!(decoder.next_message(), Ok(Some(Backend::CopyData(Vec::new()))));
}

#[test]
fn a_describe_cannot_be_read_as_a_data_row() {
    // The tags we write collide with backend tags, but the bodies differ, so there is no round trip for them.
    // Describe's body, for the portal named "", is 'P' and a NUL: as a DataRow that is a count of 0x5000 =
    // 20480 columns, which is more than the bytes that are left can hold.
    assert_eq!(decode_body(b'D', b"P\0"), Err(Error::Protocol("a row has more columns than bytes")));
    // Execute's body is five NULs: as an ErrorResponse the first ends the fields and four bytes are left over.
    assert_eq!(decode_body(b'E', &[0, 0, 0, 0, 0]), Err(Error::Protocol("a message has bytes left over")));
    // Sync's body is empty: as a ParameterStatus it has no name, and no NUL to end one.
    assert_eq!(decode_body(b'S', b""), Err(Error::Protocol("a string has no end")));
}
