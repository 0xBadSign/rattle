//! The RFC 8259 edges of `decode` and `encode`, one behaviour at a time:
//! the byte each refusal names, how white space and escapes are read, how a
//! number is written, and what a string is written as.

use crate::{decode, encode, quote, Refused, Value, MAX_DEPTH};

fn number_of(text: &str) -> f64 {
    match decode(text) {
        Ok(Value::Number(n)) => n,
        other => panic!("{text:?} gave {other:?}"),
    }
}

fn string_of(text: &str) -> String {
    match decode(text) {
        Ok(Value::String(s)) => s,
        other => panic!("{text:?} gave {other:?}"),
    }
}

#[test]
fn a_refusal_names_the_byte_it_stopped_at() {
    // RFC 8259 section 2: a value, and nothing but white space after it. A
    // reader that says where it stopped can be shown to whoever sent the
    // text, so each of these names the byte it read last.
    let cases: [(&str, usize, &str); 36] = [
        // No value at all.
        ("", 0, "no value"),
        (" ", 1, "no value"),
        ("  ", 2, "no value"),
        ("[", 1, "no value"),
        ("{\"a\":", 5, "no value"),
        // A byte that starts no value.
        ("  x", 2, "not a value"),
        ("tru", 0, "not a value"),
        ("nul", 0, "not a value"),
        (".5", 0, "not a value"),
        ("[1,]", 3, "not a value"),
        ("fals", 0, "not a value"),
        // Text after the value.
        ("truex", 4, "text after the value"),
        ("1 2", 2, "text after the value"),
        ("[] []", 3, "text after the value"),
        ("true false", 5, "text after the value"),
        // Numbers.
        ("01", 0, "leading zero"),
        ("-01", 1, "leading zero"),
        ("-", 1, "expected a digit"),
        ("1.", 2, "expected a digit after ."),
        ("1e", 2, "expected a digit in the exponent"),
        ("1e+", 3, "expected a digit in the exponent"),
        ("1e400", 0, "number too large"),
        ("-1e400", 0, "number too large"),
        // Objects.
        ("{a:1}", 1, "expected a key"),
        ("{\"a\"}", 4, "expected :"),
        ("{\"a\"", 4, "expected :"),
        ("{\"a\":1,}", 7, "expected a key"),
        ("{\"k\":1,\"k\":2}", 7, "repeated key"),
        // Arrays.
        ("[1 2]", 3, "expected , or ]"),
        // Strings.
        ("\"abc", 4, "unclosed string"),
        ("\"\\", 2, "unclosed escape"),
        ("\"a\\x\"", 4, "unknown escape"),
        ("\"\\u12\"", 3, "short \\u escape"),
        ("\"\\u00g0\"", 3, "bad \\u escape"),
        ("\"a\u{1}b\"", 2, "control character in string"),
        ("\"\\ud800\"", 7, "lone high surrogate"),
    ];
    for (text, at, why) in cases {
        assert_eq!(decode(text), Err(Refused { at, why }), "{text:?}");
    }
}

#[test]
fn a_lone_low_surrogate_and_a_lone_high_one_are_refused_where_they_end() {
    assert_eq!(decode("\"\\udc00\""), Err(Refused { at: 7, why: "lone low surrogate" }));
    // A high surrogate followed by anything but `\u` is a lone one.
    assert_eq!(decode("\"\\ud800\\u0041\""), Err(Refused { at: 13, why: "lone high surrogate" }));
    assert_eq!(decode("\"\\ud800\\ud800\""), Err(Refused { at: 13, why: "lone high surrogate" }));
    assert_eq!(decode("\"\\ud800x\""), Err(Refused { at: 7, why: "lone high surrogate" }));
}

#[test]
fn the_ends_of_the_surrogate_range_are_read_as_themselves() {
    // D7FF is below the surrogates and E000 above them, so both are a
    // character of their own; DBFF and DFFF are the ends of the pair.
    assert_eq!(string_of("\"\\ud7ff\""), "\u{d7ff}");
    assert_eq!(string_of("\"\\ue000\""), "\u{e000}");
    assert_eq!(string_of("\"\\uffff\""), "\u{ffff}");
    assert_eq!(string_of("\"\\udbff\\udfff\""), "\u{10ffff}");
    assert_eq!(string_of("\"\\ud800\\udc00\""), "\u{10000}");
    assert_eq!(string_of("\"\\u0041\\u00e9\""), "Aé");
    // The escapes of the standard, and a slash written either way.
    assert_eq!(string_of("\"\\\"\\\\\\/\\b\\f\\n\\r\\t\""), "\"\\/\u{8}\u{c}\n\r\t");
    assert_eq!(string_of("\"\\u0000\""), "\0");
}

#[test]
fn every_prefix_of_a_document_is_refused_and_never_a_shorter_value() {
    // A value that starts with `{`, `[` or `"` cannot end early: no prefix
    // of its text is a value of its own, so a cut is always refused, and the
    // refusal names a byte of the text and never one past its end.
    for text in ["{\"a\":[1,2,3]}", "[{\"k\":true},null]", "\"a string\"", "[[[]]]"] {
        for cut in 0..text.len() {
            let error = match decode(&text[..cut]) {
                Err(error) => error,
                Ok(value) => panic!("cut at {cut} of {text:?} was read as {value:?}"),
            };
            assert!(error.at <= cut, "cut at {cut} of {text:?} named byte {}", error.at);
        }
        assert!(decode(text).is_ok(), "{text:?}");
    }
}

#[test]
fn every_white_space_byte_is_read_between_the_parts_of_a_value() {
    // RFC 8259 section 2: space, tab, line feed and carriage return, and no
    // other byte, may come between the tokens.
    let spaced = "\u{20}{\u{20}\"a\"\t:\r[1,\n2]\u{20}}\u{20}";
    assert_eq!(
        decode(spaced),
        Ok(Value::Object(vec![("a".into(), Value::Array(vec![Value::Number(1.0), Value::Number(2.0)]))]))
    );
    // A vertical tab is no white space, and is refused where it stands.
    assert_eq!(decode("\u{b}1"), Err(Refused { at: 0, why: "not a value" }));
    assert_eq!(decode("[1,\u{b}2]"), Err(Refused { at: 3, why: "not a value" }));
}

#[test]
fn a_number_is_read_as_the_nearest_f64_the_standard_parser_finds() {
    // RFC 8259 section 6: the grammar is the one of a JSON number, and the
    // value is the one a reader of `f64` gets, so the crate must agree with
    // it on the numbers below the 15-digit shortcut and on those above it.
    let texts = [
        "0", "-0", "0.0", "-0.0", "1", "-1", "1.5", "1e2", "1E2", "1e+2", "1e-2", "-2.5e-3", "0e0", "-0e-0", "2e-400",
        "123456789012345", "1234567890123456", "9007199254740993", "12345678901234567890", "1e308", "0.1", "1.7976931348623157e308",
    ];
    for text in texts {
        let read = number_of(text);
        let standard: f64 = text.parse().unwrap_or_else(|e| panic!("{text:?} gave {e:?}"));
        assert_eq!(read.to_bits(), standard.to_bits(), "{text}");
        assert!(read.is_finite(), "{text}");
    }
    // The sign of a zero is kept: `-0` is not `0`.
    assert_ne!(number_of("-0").to_bits(), number_of("0").to_bits());
    // A number too large for an f64 is refused, not read as an infinity.
    assert_eq!(decode("1e309"), Err(Refused { at: 0, why: "number too large" }));
    assert_eq!(decode("[-1e309]"), Err(Refused { at: 1, why: "number too large" }));
}

#[test]
fn nesting_counts_arrays_and_objects_together() {
    // A hostile body cannot drive the stack: `MAX_DEPTH` levels are read,
    // and the byte that would open the next one is refused.
    let next = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
    assert_eq!(decode(&next), Err(Refused { at: MAX_DEPTH, why: "nested too deep" }));
    let fits = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
    assert!(decode(&fits).is_ok());
    // Sixty-four of each is a level of each, so 128 in all, and one more is
    // refused.
    let mut mixed = String::new();
    for _ in 0..64 {
        mixed.push('[');
    }
    for _ in 0..64 {
        mixed.push_str("{\"a\":");
    }
    mixed.push('1');
    for _ in 0..64 {
        mixed.push('}');
    }
    for _ in 0..64 {
        mixed.push(']');
    }
    assert!(decode(&mixed).is_ok());
    let mut deeper = String::from("[");
    deeper.push_str(&mixed);
    deeper.push(']');
    assert_eq!(decode(&deeper).unwrap_err().why, "nested too deep");
    // An object at the limit is refused the same way, at its own byte.
    let objects = format!("{}1{}", "{\"a\":".repeat(MAX_DEPTH + 1), "}".repeat(MAX_DEPTH + 1));
    assert_eq!(decode(&objects).unwrap_err().why, "nested too deep");
}

#[test]
fn an_object_keeps_the_order_of_its_keys_and_get_finds_a_value_by_its_key() {
    let text = "{\"b\":1,\"a\":2,\"c\":3}";
    let Ok(Value::Object(entries)) = decode(text) else { panic!() };
    let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["b", "a", "c"]);
    assert_eq!(encode(&Value::Object(entries)), text);
    // `get` finds the value of a key it names, and nothing of another kind.
    let value = decode(text).unwrap();
    assert_eq!(value.get("a"), Some(&Value::Number(2.0)));
    assert_eq!(value.get("z"), None);
    assert_eq!(Value::Number(1.0).get("a"), None);
    assert_eq!(Value::Array(vec![]).get("0"), None);
    assert_eq!(Value::Null.get("a"), None);
    // An empty object and an empty array are values of their own.
    assert_eq!(decode("{}"), Ok(Value::Object(Vec::new())));
    assert_eq!(decode("[]"), Ok(Value::Array(Vec::new())));
    assert_eq!(encode(&Value::Object(Vec::new())), "{}");
    assert_eq!(encode(&Value::Array(Vec::new())), "[]");
}

#[test]
fn a_whole_number_is_written_as_a_whole_number() {
    // An `f64` below 2^53 that is whole prints as the integer it is, and so
    // does the one that is exactly 2^53; -0 keeps its sign.
    for (n, text) in [
        (0.0, "0"),
        (-0.0, "-0"),
        (1.0, "1"),
        (-1.0, "-1"),
        (255.0, "255"),
        (1234567890123.0, "1234567890123"),
        (9007199254740991.0, "9007199254740991"),
        (9007199254740992.0, "9007199254740992"),
        (10000000000000000.0, "10000000000000000"),
        (0.5, "0.5"),
        (1.5, "1.5"),
        (-2.25, "-2.25"),
        (1e21, "1000000000000000000000"),
    ] {
        assert_eq!(encode(&Value::Number(n)), text, "{n:?}");
        // And the text reads back as the same number, bit for bit.
        assert_eq!(number_of(text).to_bits(), n.to_bits(), "{text}");
    }
    // A number with no JSON form has none at all, so it is written as null,
    // as `JSON.stringify` writes it.
    for n in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN, -f64::NAN] {
        assert_eq!(encode(&Value::Array(vec![Value::Number(n)])), "[null]", "{n:?}");
    }
}

#[test]
fn a_written_number_reads_back_as_the_number_it_was() {
    // Rust writes the shortest text that reads back as the same `f64`, which
    // is what a caller needs to read a number out of a document again.
    let numbers = [0.0, -0.0, 1.0, -1.0, 0.1, 1.0 / 3.0, 2.5, 1e-7, 1e300, -1e300, f64::MIN_POSITIVE, 5e-324, f64::MAX, 12345.6789];
    for n in numbers {
        let text = encode(&Value::Number(n));
        let read = number_of(&text);
        assert_eq!(read.to_bits(), n.to_bits(), "{n:?} was written {text}");
    }
}

#[test]
fn a_string_is_written_with_only_the_escapes_the_rfc_names() {
    // RFC 8259 section 7: `"` and `\` are escaped, and so are the control
    // characters, the two short forms for a newline, a carriage return and a
    // tab first. Every other byte is written as itself.
    for byte in 0u8..=0x1f {
        let want = match byte {
            b'\n' => "\\n".to_string(),
            b'\r' => "\\r".to_string(),
            b'\t' => "\\t".to_string(),
            other => format!("\\u{other:04x}"),
        };
        let input = String::from_utf8(vec![byte]).expect("ASCII");
        let mut written = String::new();
        quote(&input, &mut written);
        assert_eq!(written, format!("\"{want}\""), "{byte:#04x}");
    }
    assert_eq!(encode(&Value::String("\u{1}\"".into())), "\"\\u0001\\\"\"");
    assert_eq!(encode(&Value::String("a\\b".into())), "\"a\\\\b\"");
    assert_eq!(encode(&Value::String("\n\r\t".into())), "\"\\n\\r\\t\"");
    // A byte above the control range is not escaped, DEL and a line
    // separator included: JSON has no escape for them, and none is needed.
    assert_eq!(quote_of("\u{7f}"), "\"\u{7f}\"");
    assert_eq!(quote_of("é"), "\"é\"");
    assert_eq!(quote_of("\u{2028}\u{2029}"), "\"\u{2028}\u{2029}\"");
    assert_eq!(quote_of("😀"), "\"😀\"");
    // A string of many parts is written at once: every run is copied as it
    // stands, escapes and all.
    assert_eq!(quote_of("a\tb\nc\\d\"e"), "\"a\\tb\\nc\\\\d\\\"e\"");
}

fn quote_of(text: &str) -> String {
    let mut out = String::new();
    quote(text, &mut out);
    out
}

#[test]
fn quote_adds_one_string_to_what_is_there_and_encode_writes_the_same() {
    // A program that puts its JSON together piece by piece, as a frame of a
    // web page does, writes strings with `quote` and gets what `encode` gets.
    let mut out = String::from("{\"name\":");
    quote("a \"b\"", &mut out);
    out.push('}');
    assert_eq!(out, "{\"name\":\"a \\\"b\\\"\"}");
    assert_eq!(out, encode(&Value::Object(vec![("name".into(), Value::String("a \"b\"".into()))])));
    // An empty string is two quotes, and a comma in it is no escape.
    assert_eq!(quote_of(""), "\"\"");
    assert_eq!(quote_of(","), "\",\"");
}

#[test]
fn every_kind_of_string_reads_back_through_encode() {
    let strings = [
        "".to_string(),
        "a".to_string(),
        "\0".to_string(),
        "\u{1f}\u{20}\u{7f}".to_string(),
        "\"\\/\u{8}\u{c}".to_string(),
        "\n\r\t".to_string(),
        "é".to_string(),
        "😀".to_string(),
        "\u{2028}\u{2029}".to_string(),
        "\u{d7ff}\u{e000}\u{ffff}".to_string(),
        "\u{10ffff}".to_string(),
        "the \\\"quick\\\" brown fox".to_string(),
        "中文字符".to_string(),
    ];
    for text in strings {
        let written = encode(&Value::String(text.clone()));
        assert_eq!(decode(&written), Ok(Value::String(text.clone())), "{text:?} was written {written}");
    }
}

#[test]
fn a_document_of_every_kind_of_value_reads_back_through_encode() {
    let value = Value::Object(vec![
        ("null".into(), Value::Null),
        ("bool".into(), Value::Array(vec![Value::Bool(true), Value::Bool(false)])),
        ("number".into(), Value::Array(vec![Value::Number(0.0), Value::Number(-1.5), Value::Number(1e300)])),
        ("string".into(), Value::String("\u{0}\"\\\n".into())),
        ("nested".into(), Value::Object(vec![("empty".into(), Value::Array(Vec::new()))])),
    ]);
    let text = encode(&value);
    assert_eq!(decode(&text), Ok(value));
    // The text holds no white space at all: `encode` writes the compact form.
    assert!(!text.contains(' '));
    assert!(!text.contains('\n'));
}

#[test]
fn the_accessors_answer_for_the_variant_they_are_on_and_no_other() {
    assert_eq!(Value::String("s".into()).as_str(), Some("s"));
    assert_eq!(Value::String("s".into()).as_f64(), None);
    assert_eq!(Value::Number(1.5).as_f64(), Some(1.5));
    assert_eq!(Value::Number(1.5).as_str(), None);
    assert_eq!(Value::Bool(true).as_str(), None);
    assert_eq!(Value::Bool(true).as_f64(), None);
    assert_eq!(Value::Null.as_str(), None);
    assert_eq!(Value::Null.as_f64(), None);
    assert_eq!(Value::Array(vec![Value::Number(1.0)]).as_f64(), None);
    // A key of an object may be any string, an empty one included.
    let value = decode("{\"\":1,\"a b\":2}").unwrap();
    assert_eq!(value.get(""), Some(&Value::Number(1.0)));
    assert_eq!(value.get("a b"), Some(&Value::Number(2.0)));
}
