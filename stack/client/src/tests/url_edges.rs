//! The rest of what the `url` module doc claims: the port's range, the
//! fragment and the query, the bytes a path may hold, the text a `Url` gives
//! back, and the references of RFC 3986 section 5.2 that `tests.rs` does not
//! name.

use crate::url::Url;
use crate::Error;

fn url(text: &str) -> Url {
    Url::parse(text).unwrap_or_else(|e| panic!("{text:?} gave {e:?}"))
}

fn refused(text: &str) -> bool {
    matches!(Url::parse(text), Err(Error::BadUrl(_)))
}

#[test]
fn a_port_is_a_number_from_one_to_65535_and_leading_zeros_are_read() {
    // The port is a number, so `0080` is 80, and `Host` leaves out the port
    // of the scheme (RFC 9110 section 7.2: the host and the port, the port
    // only when it is not the default one).
    let cases = [
        ("http://h:1/", 1, "h:1"),
        ("http://h:65535/", 65535, "h:65535"),
        ("http://h:0080/", 80, "h"),
        ("http://h:00080/x", 80, "h"),
        ("http://h:0081/x", 81, "h:81"),
        ("http://h:443/", 443, "h:443"),
        ("http://h:/", 80, "h"),
        ("http://h", 80, "h"),
        ("https://h:1/", 1, "h:1"),
        ("https://h:65535/", 65535, "h:65535"),
        ("https://h:0443/", 443, "h"),
        ("https://h:0080/", 80, "h:80"),
        ("https://h:/x", 443, "h"),
        ("https://h", 443, "h"),
    ];
    for (text, port, authority) in cases {
        let parsed = url(text);
        let host_field = parsed.authority();
        assert_eq!((parsed.port, host_field.as_str()), (port, authority), "{text}");
    }
}

#[test]
fn a_port_outside_one_to_65535_is_refused() {
    // Line feeds, white space and signs are no part of a port either: they
    // would be a different port to another reader.
    for text in [
        "http://h:0/",
        "http://h:00/",
        "http://h:65536/",
        "http://h:99999/",
        "http://h:+80/",
        "http://h:-1/",
        "http://h:0x10/",
        "http://h:8_0/",
        "http://h: 80/",
        "http://h:80 /",
        "http://h:8.0/",
        "https://h:0/",
        "https://h:65536/",
    ] {
        assert!(refused(text), "{text:?} gave {:?}", Url::parse(text));
    }
    // A number too big for a port, and a port of zero, say what was wrong.
    assert_eq!(Url::parse("http://h:65536/"), Err(Error::BadUrl("the port is 1 to 65535")));
    assert_eq!(Url::parse("http://h:0/"), Err(Error::BadUrl("the port is 1 to 65535")));
    assert_eq!(Url::parse("http://h:+80/"), Err(Error::BadUrl("not a port")));
}

#[test]
fn a_url_shorter_than_a_scheme_is_refused_with_one_reason() {
    // None of these is long enough to hold `http://` or `https://`, so the
    // same reason comes back for all of them.
    let reason = Err(Error::BadUrl("only http:// and https:// URLs are read"));
    for text in ["", "h", "http", "http:", "http:/", "HTTP:/", "https", "https:", "https:/", "HTTPS:/", "http:?x", "h://x"] {
        assert_eq!(Url::parse(text), reason, "{text:?}");
    }
}

#[test]
fn a_scheme_is_read_in_any_letter_case() {
    for text in ["http://h/x", "HTTP://h/x", "hTtP://h/x", "Http://h/x"] {
        let parsed = url(text);
        assert_eq!((parsed.secure, parsed.port, parsed.target.as_str()), (false, 80, "/x"), "{text}");
    }
    for text in ["https://h/x", "HTTPS://h/x", "hTtPs://h/x", "HttpS://h/x"] {
        let parsed = url(text);
        assert_eq!((parsed.secure, parsed.port, parsed.target.as_str()), (true, 443, "/x"), "{text}");
    }
    // The text a `Url` gives back names the scheme in lower case.
    assert_eq!(url("HTTPS://h/x").to_string(), "https://h/x");
    assert_eq!(url("HtTp://h/").to_string(), "http://h/");
}

#[test]
fn a_fragment_is_dropped_wherever_it_starts() {
    // RFC 3986 section 3.5: a fragment is not sent to the server, and
    // nothing of it may reach the request line.
    let cases = [
        ("http://h#f", "/"),
        ("http://h#", "/"),
        ("http://h/#", "/"),
        ("http://h/p#f", "/p"),
        ("http://h/p#f?q", "/p"),
        ("http://h/p?q#f", "/p?q"),
        ("http://h/p#a#b", "/p"),
        ("http://h/a#/b?c", "/a"),
        ("http://h#?q", "/"),
        ("http://h:81/p#f", "/p"),
        ("HTTPS://h/p?q=1#x/y", "/p?q=1"),
        ("http://[::1]:9/p#f", "/p"),
    ];
    for (text, target) in cases {
        assert_eq!(url(text).target, target, "{text}");
    }
}

#[test]
fn a_query_with_no_path_before_it_gets_a_slash() {
    // An empty path is `/`, and a target always starts with it (RFC 9112
    // section 3.2.1: origin-form is an absolute path, empty never).
    let cases = [("http://h?x=1", "/?x=1"), ("http://h?", "/?"), ("http://h/?x", "/?x"), ("http://h?a=?/#", "/?a=?/")];
    for (text, target) in cases {
        assert_eq!(url(text).target, target, "{text}");
    }
}

#[test]
fn a_path_and_query_may_hold_any_visible_ascii_byte() {
    // The target may hold every byte from 0x21 to 0x7e, `#` and `?` only
    // where they mean themselves, so a request line can hold it as it is.
    for byte in 0x21u8..=0x7e {
        let text = format!("http://h/a{}a", char::from(byte));
        let parsed = url(&text);
        let want = if byte == b'#' { "/a".to_string() } else { format!("/a{}a", char::from(byte)) };
        assert_eq!(parsed.target, want, "{byte:#04x}");
    }
}

#[test]
fn a_path_with_a_space_a_control_byte_or_a_non_ascii_byte_is_refused() {
    // A space would end the request line, and a control byte could end it
    // too, so neither may be in the target.
    for byte in 0x00u8..=0x20 {
        let text = format!("http://h/a{}a", char::from(byte));
        assert!(refused(&text), "{byte:#04x} was accepted as {:?}", Url::parse(&text));
    }
    assert!(refused("http://h/a\u{7f}a"));
    assert!(refused("http://h/a\u{e9}a"));
    assert!(refused("http://h/a\u{80}a"));
    assert_eq!(Url::parse("http://h/a b"), Err(Error::BadUrl("the path and query hold a space, control or non-ASCII byte")));
}

#[test]
fn an_authority_must_be_a_host_and_a_port() {
    // A colon that is not a port after a host, a bracket that does not close,
    // and a bracket that holds no address are all refused.
    for text in [
        "http://:80/",
        "http://:/",
        "http://h:80:80/",
        "http://[::1/",
        "http://[::1]x/",
        "http://[]/",
        "http://[1.2.3.4]/",
        "http://[::1]:x/",
        "http://[::1]:0/",
        "http://[::1]:65536/",
        "http://[/",
        "http://]/",
        "https://:443/",
    ] {
        assert!(refused(text), "{text:?} gave {:?}", Url::parse(text));
    }
    // The port of an IPv6 address is read after the closing bracket, and the
    // `Host` field puts the brackets back.
    let parsed = url("http://[2001:db8::1]:8080/p");
    assert_eq!((parsed.host.as_str(), parsed.port), ("2001:db8::1", 8080));
    assert_eq!(parsed.authority(), "[2001:db8::1]:8080");
    let parsed = url("https://[::1]/");
    assert_eq!((parsed.host.as_str(), parsed.port, parsed.authority().as_str()), ("::1", 443, "[::1]"));
}

#[test]
fn a_url_writes_itself_back_as_the_url_it_was_read_from() {
    // `Display` gives the text that `Request::new` takes, and reading that
    // text back gives the same URL.
    let cases = [
        ("http://example.com", "http://example.com/"),
        ("http://example.com:80/", "http://example.com/"),
        ("http://example.com:8080/a?b", "http://example.com:8080/a?b"),
        ("https://example.com/", "https://example.com/"),
        ("https://example.com:443/x", "https://example.com/x"),
        ("https://example.com:80/x", "https://example.com:80/x"),
        ("HTTP://Example.com:0080/A", "http://Example.com/A"),
        ("http://[::1]:9/p", "http://[::1]:9/p"),
        ("http://[::1]", "http://[::1]/"),
        ("https://[2001:db8::1]:443/", "https://[2001:db8::1]/"),
        ("http://127.0.0.1:8080/x", "http://127.0.0.1:8080/x"),
        ("http://h/?q", "http://h/?q"),
        ("http://h/p?", "http://h/p?"),
    ];
    for (text, written) in cases {
        let parsed = url(text);
        assert_eq!(parsed.to_string(), written, "{text}");
        assert_eq!(url(written), parsed, "{text}");
    }
}

#[test]
fn a_reference_with_a_colon_before_a_slash_is_a_whole_url() {
    // RFC 3986 section 4.2: a scheme ends at the first `:`, and only a scheme
    // this client reads makes a whole URL.
    let base = url("http://h/a/b");
    for reference in ["x:y", "a:b/c", "http:g", "javascript:alert(1)", "ftp://o/p", "mailto:a@b"] {
        assert!(matches!(base.join(reference), Err(Error::BadUrl(_))), "{reference:?}");
    }
    // A colon after a `/` is part of the path.
    let cases = [
        ("a/b:c", "http://h/a/a/b:c"),
        ("?x:y", "http://h/a/b?x:y"),
        ("./a:b", "http://h/a/a:b"),
        ("/a:b", "http://h/a:b"),
        ("//o:9/c:d", "http://o:9/c:d"),
    ];
    for (reference, text) in cases {
        let joined = base.join(reference).unwrap_or_else(|e| panic!("{reference:?} gave {e:?}"));
        assert_eq!(joined.to_string(), text, "{reference:?}");
    }
}

#[test]
fn a_reference_that_names_a_host_keeps_the_scheme_of_the_base() {
    // RFC 3986 section 5.2.2: a reference of the form `//host/path` takes the
    // scheme of the base, and the port of the new authority or its default.
    let cases = [
        ("http://h:81/a", "//other:9/p", "http://other:9/p"),
        ("http://h:81/a", "//other", "http://other/"),
        ("https://h/a", "//other/p", "https://other/p"),
        ("https://h:81/a", "//other", "https://other/"),
        ("https://h/a", "//other:8443/x?y", "https://other:8443/x?y"),
    ];
    for (base, reference, text) in cases {
        let joined = url(base).join(reference).unwrap_or_else(|e| panic!("{reference:?} gave {e:?}"));
        assert_eq!(joined.to_string(), text, "{base} and {reference:?}");
    }
    for reference in ["//", "///p", "//u@h/p", "//h:0/p", "//h:99999/p"] {
        assert!(matches!(url("http://h/").join(reference), Err(Error::BadUrl(_))), "{reference:?}");
    }
}

#[test]
fn the_dot_segments_of_a_new_path_are_removed() {
    // RFC 3986 section 5.2.4: a `.` segment names the directory it is in, a
    // `..` segment the one above, and neither is sent.
    let base = url("http://h/a/b");
    let cases = [
        ("c", "http://h/a/c"),
        ("c/", "http://h/a/c/"),
        ("./c", "http://h/a/c"),
        ("../c", "http://h/c"),
        (".", "http://h/a/"),
        ("..", "http://h/"),
        ("./", "http://h/a/"),
        (".//", "http://h/a//"),
        ("c/./d", "http://h/a/c/d"),
        ("c/../d", "http://h/a/d"),
        ("/a/../../b", "http://h/b"),
        ("/./c", "http://h/c"),
        ("/../c", "http://h/c"),
        ("c/../d?q", "http://h/a/d?q"),
    ];
    for (reference, text) in cases {
        let joined = base.join(reference).unwrap_or_else(|e| panic!("{reference:?} gave {e:?}"));
        assert_eq!(joined.to_string(), text, "{reference:?}");
    }
    // At the root, a `..` stays at the root.
    assert_eq!(url("http://h/").join("..").unwrap().to_string(), "http://h/");
    assert_eq!(url("http://h/").join("c").unwrap().to_string(), "http://h/c");
    // A reference given whole has its dot segments removed too.
    assert_eq!(url("http://h/a").join("http://o/./a/../b").unwrap().to_string(), "http://o/b");
}

#[test]
fn a_query_alone_keeps_the_path_as_it_is() {
    // A `?query` reference replaces the query only: the path it names is the
    // one of the base, dot segments and all.
    let base = url("http://h/a/b");
    let cases = [("?", "http://h/a/b?"), ("?x", "http://h/a/b?x"), ("?..", "http://h/a/b?.."), ("?a/../b", "http://h/a/b?a/../b")];
    for (reference, text) in cases {
        let joined = base.join(reference).unwrap_or_else(|e| panic!("{reference:?} gave {e:?}"));
        assert_eq!(joined.to_string(), text, "{reference:?}");
    }
    // The query of the base is replaced, never kept beside the new one.
    assert_eq!(url("https://h:8443/a/b?q=1").join("?y").unwrap().to_string(), "https://h:8443/a/b?y");
    assert_eq!(url("https://h:8443/a/b?q=1").join("c").unwrap().to_string(), "https://h:8443/a/c");
}

#[test]
fn an_empty_reference_names_the_base_itself() {
    let base = url("https://h:8443/a/b?q=1#f");
    assert_eq!(base.join(""), Ok(base.clone()));
    assert_eq!(base.join("#f"), Ok(base.clone()));
    assert_eq!(base.join("#").map(|u| u.to_string()), Ok("https://h:8443/a/b?q=1".to_string()));
}

#[test]
fn a_reference_is_checked_like_a_url() {
    // Whatever the reference is, the URL it makes obeys the rules of
    // `parse`: no space, no control byte, no non-ASCII byte in the target.
    let base = url("http://h/a/b");
    for reference in ["a b", "/a\u{7f}b", "?\u{e9}", "\u{0}", "c\u{1f}d", "/a\nb"] {
        assert!(matches!(base.join(reference), Err(Error::BadUrl(_))), "{reference:?} gave {:?}", base.join(reference));
    }
}

#[test]
fn a_joined_url_writes_itself_back_as_the_same_url() {
    // What `join` gives is text that `parse` reads back as itself: the shape
    // that a caller passes to `Request::new` after a redirect.
    let bases = ["http://h/a/b", "https://h:8443/a/b?q", "http://[::1]:9/x", "http://h/"];
    let references =
        ["", "c", "/x", "//o/p", "?q", "../c", "./d/", "http://o/a/../b", "HTTPS://O:8443/P?Q", "d/e:f", "?a:b", "."];
    for base in bases {
        let parsed = url(base);
        for reference in references {
            let Ok(joined) = parsed.join(reference) else { continue };
            let text = joined.to_string();
            assert_eq!(url(&text), joined, "{base} and {reference:?} gave {text}");
            // Reading the text again at the same base gives the same URL.
            assert_eq!(parsed.join(&text), Ok(joined), "{base} and {text}");
        }
    }
}

#[test]
fn the_host_field_carries_the_port_only_when_it_is_not_the_scheme_one() {
    // RFC 9110 section 7.2: `Host` is the authority, and the port is left out
    // when it is the default one for the scheme.
    let cases = [
        ("http://h/", "h"),
        ("http://h:80/", "h"),
        ("http://h:81/", "h:81"),
        ("https://h/", "h"),
        ("https://h:443/", "h"),
        ("https://h:80/", "h:80"),
        ("http://h:443/", "h:443"),
        ("http://[::1]/", "[::1]"),
        ("http://[::1]:80/", "[::1]"),
        ("http://[::1]:81/", "[::1]:81"),
        ("https://[::1]:443/", "[::1]"),
    ];
    for (text, authority) in cases {
        assert_eq!(url(text).authority(), authority, "{text}");
    }
}
