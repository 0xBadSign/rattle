//! The rest of what the `cookie` module doc claims, on a jar with a clock
//! the test moves: the name and value grammar, the limits of a default jar,
//! the order of equals, an expiry that saturates, and the prefixes in any
//! letter case.

use crate::cookie::{Cookie, Jar, Limits};

const NOW: u64 = 1_000_000;

fn new_jar() -> Jar {
    Jar::new(Limits::default())
}

#[test]
fn a_jar_holds_nothing_until_a_cookie_is_stored() {
    let jar = new_jar();
    assert_eq!(jar.cookie_header("example.com", "/", false, NOW), None);
    assert_eq!(jar.cookie_header("example.com", "/", true, NOW), None);
    assert!(jar.cookies().is_empty());
    // A cookie of another host is never sent here.
    let mut jar = new_jar();
    jar.store("elsewhere.com", "/", false, NOW, &["sid=abc"]);
    assert_eq!(jar.cookie_header("example.com", "/", false, NOW), None);
    assert_eq!(jar.cookie_header("elsewhere.com", "/", false, NOW), Some("sid=abc".to_string()));
}

#[test]
fn the_default_limits_are_fifty_a_host_and_two_hundred_in_all() {
    assert_eq!(Limits::default(), Limits { per_host: 50, total: 200 });
}

#[test]
fn a_default_jar_keeps_the_newest_fifty_cookies_of_one_host() {
    // Past the limit of the host, the oldest cookie of that host goes first
    // (RFC 6265bis section 5.7).
    let mut jar = new_jar();
    for i in 0..60u64 {
        jar.store("example.com", "/", false, NOW + i, &[&format!("c{i}=1")]);
    }
    assert_eq!(jar.cookies().len(), 50);
    let names: Vec<&str> = jar.cookies().iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names.first().map(|n| *n), Some("c10"));
    assert_eq!(names.last().map(|n| *n), Some("c59"));
    // Every cookie the jar keeps is one it sends to the host and the path it
    // was set for: the field of a request to that host and path names it.
    for cookie in jar.cookies() {
        let header = jar.cookie_header(&cookie.domain, &cookie.path, cookie.secure, NOW + 100).unwrap_or_default();
        let pair = format!("{}=1", cookie.name);
        assert!(header.split("; ").any(|sent| sent == pair), "{} is missing from {header}", cookie.name);
    }
}

#[test]
fn a_replacement_is_not_an_addition_and_evicts_nothing() {
    let mut jar = Jar::new(Limits { per_host: 5, total: 1 });
    jar.store("h.com", "/", false, NOW, &["x=1"]);
    // The same name, domain and path replaces: no other cookie is lost.
    jar.store("h.com", "/", false, NOW + 1, &["x=2"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookies()[0].value, "2");
    assert_eq!(jar.cookies()[0].creation, NOW);
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW + 1), Some("x=2".to_string()));
    // A cookie of a new name needs room, and the oldest is evicted for it.
    jar.store("h.com", "/", false, NOW + 2, &["y=3"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW + 2), Some("y=3".to_string()));
}

#[test]
fn the_per_host_limit_is_kept_without_touching_another_host() {
    let mut jar = Jar::new(Limits { per_host: 2, total: 10 });
    jar.store("a.com", "/", false, NOW, &["a=1"]);
    jar.store("b.com", "/", false, NOW + 1, &["b=2"]);
    jar.store("a.com", "/", false, NOW + 2, &["c=3"]);
    // `a.com` is full: its oldest cookie goes, not the one of `b.com`.
    jar.store("a.com", "/", false, NOW + 3, &["d=4"]);
    assert_eq!(jar.cookies().len(), 3);
    assert_eq!(jar.cookie_header("a.com", "/", false, NOW + 3), Some("c=3; d=4".to_string()));
    assert_eq!(jar.cookie_header("b.com", "/", false, NOW + 3), Some("b=2".to_string()));
}

#[test]
fn a_name_may_hold_any_token_byte_and_no_other() {
    // RFC 9110 section 5.6.2: a cookie name is a token.
    let tokens = "!#$%&'*+-.^_`|~";
    for byte in tokens.bytes() {
        let field = format!("a{}a=1", char::from(byte));
        let mut jar = new_jar();
        jar.store("h.com", "/", false, NOW, &[&field]);
        assert_eq!(jar.cookies().len(), 1, "{field:?} was refused");
        assert_eq!(jar.cookies()[0].name, format!("a{}a", char::from(byte)));
    }
    for byte in [b'(', b')', b'<', b'>', b'@', b',', b':', b'\\', b'"', b'/', b'[', b']', b'?', b'{', b'}', b' ', 0x7f] {
        let field = format!("a{}a=1", char::from(byte));
        let mut jar = new_jar();
        jar.store("h.com", "/", false, NOW, &[&field]);
        assert!(jar.cookies().is_empty(), "{field:?} was stored as {:?}", jar.cookies());
    }
    // A name that is empty is no name.
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["=1"]);
    assert!(jar.cookies().is_empty());
}

#[test]
fn a_value_may_hold_every_cookie_octet_and_no_other_byte() {
    // RFC 6265bis section 5.2: a value is cookie octets, which leave out the
    // space, the double quote, the comma, the semicolon and the backslash.
    for byte in 0x21u8..=0x7e {
        // `;` starts the attributes and a space is trimmed away, so neither
        // can be part of a value it is given.
        if byte == b';' || byte == b' ' {
            continue;
        }
        let octet = byte == 0x21 || (0x23..=0x2b).contains(&byte) || (0x2d..=0x3a).contains(&byte) || (0x3c..=0x5b).contains(&byte) || (0x5d..=0x7e).contains(&byte);
        let field = format!("a={}", char::from(byte));
        let mut jar = new_jar();
        jar.store("h.com", "/", false, NOW, &[&field]);
        let want = if octet { 1 } else { 0 };
        assert_eq!(jar.cookies().len(), want, "{byte:#04x} in {field:?} gave {:?}", jar.cookies());
        if octet {
            assert_eq!(jar.cookies()[0].value, char::from(byte).to_string(), "{byte:#04x}");
        }
    }
    // A byte outside those leaves the field refused.
    for field in ["a=\u{7f}", "a=\u{e9}", "a=\u{0}"] {
        let mut jar = new_jar();
        jar.store("h.com", "/", false, NOW, &[field]);
        assert!(jar.cookies().is_empty(), "{field:?} gave {:?}", jar.cookies());
    }
}

#[test]
fn a_value_keeps_the_equals_signs_after_the_first_one() {
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["a=b=c"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookies()[0].name, "a");
    assert_eq!(jar.cookies()[0].value, "b=c");
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW), Some("a=b=c".to_string()));
}

#[test]
fn an_empty_value_is_a_value_and_a_field_with_no_pair_is_not() {
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["a=", "novalue", "b"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookies()[0].name, "a");
    assert_eq!(jar.cookies()[0].value, "");
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW), Some("a=".to_string()));
}

#[test]
fn the_name_prefixes_are_read_in_any_letter_case() {
    // RFC 6265bis section 4.1.3: `__Secure-` asks for `Secure`, and `__Host-`
    // for `Secure`, no `Domain` and `Path=/`, in either case.
    let mut jar = new_jar();
    jar.store("h.com", "/", true, NOW, &["__secure-a=1; Secure", "__SECURE-b=1; Secure", "__Host-c=1; Secure; Path=/"]);
    assert_eq!(jar.cookies().len(), 3, "{:?}", jar.cookies());
    // Without `Secure`, both are refused, whatever the letter case.
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["__Secure-a=1", "__host-b=1; Path=/"]);
    assert!(jar.cookies().is_empty());
    // `__Host-` asks for `Path=/` itself: the default path of a deeper
    // request is not it, and neither is `//`.
    let mut jar = new_jar();
    jar.store("h.com", "/deep/page", true, NOW, &["__Host-a=1; Secure", "__Host-b=1; Secure; Path=//"]);
    assert!(jar.cookies().is_empty(), "{:?}", jar.cookies());
    jar.store("h.com", "/deep/page", true, NOW, &["__Host-c=1; Secure; Path=/"]);
    assert_eq!(jar.cookies().len(), 1);
    assert!(jar.cookies()[0].host_only);
    assert_eq!(jar.cookies()[0].path, "/");
    // A name that only starts with one underscore is no prefix at all.
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["_Secure-d=1", "_Host-e=1; Path=/"]);
    assert_eq!(jar.cookies().len(), 2, "{:?}", jar.cookies());
}

#[test]
fn a_trailing_dot_host_takes_a_host_only_cookie_and_no_domain_one() {
    // A `Domain` is matched at a dot boundary, so `example.com` does not
    // cover `example.com.` (RFC 6265bis section 5.1.3).
    let mut jar = new_jar();
    jar.store("www.example.com.", "/", false, NOW, &["sid=abc; Domain=example.com"]);
    assert!(jar.cookies().is_empty());
    jar.store("www.example.com.", "/", false, NOW, &["sid=abc"]);
    assert_eq!(jar.cookies().len(), 1);
    assert!(jar.cookies()[0].host_only);
    assert_eq!(jar.cookies()[0].domain, "www.example.com.");
    assert_eq!(jar.cookie_header("www.example.com.", "/", false, NOW), Some("sid=abc".to_string()));
    // The same name without the trailing dot is another host.
    assert_eq!(jar.cookie_header("www.example.com", "/", false, NOW), None);
}

#[test]
fn a_cookie_stored_from_a_path_that_is_no_path_gets_the_root() {
    // RFC 6265bis section 5.1.4: a request path that does not start with `/`
    // has the default path `/`.
    for target in ["", "abc", "?q", "?/x"] {
        let mut jar = new_jar();
        jar.store("h.com", target, false, NOW, &["x=1"]);
        assert_eq!(jar.cookies()[0].path, "/", "{target:?}");
        assert_eq!(jar.cookie_header("h.com", "/", false, NOW), Some("x=1".to_string()), "{target:?}");
        assert_eq!(jar.cookie_header("h.com", "/a", false, NOW), Some("x=1".to_string()), "{target:?}");
    }
}

#[test]
fn cookies_of_one_path_and_one_creation_keep_the_order_they_were_stored_in() {
    // RFC 6265bis section 5.4 orders by the length of the path and then by
    // the creation time; two cookies of the same age are sent in the order
    // the jar took them.
    let mut jar = new_jar();
    jar.store("h.com", "/x/y", false, NOW, &["a=1", "b=2", "c=3"]);
    assert_eq!(jar.cookie_header("h.com", "/x/y", false, NOW), Some("a=1; b=2; c=3".to_string()));
    jar.store("h.com", "/x/z", false, NOW, &["d=4"]);
    assert_eq!(jar.cookie_header("h.com", "/x/y", false, NOW), Some("a=1; b=2; c=3; d=4".to_string()));
    // A path that is longer is sent first, whatever its age.
    jar.store("h.com", "/x/y/z", false, NOW + 1, &["deep=1"]);
    assert_eq!(jar.cookie_header("h.com", "/x/y/z", false, NOW + 1), Some("deep=1; a=1; b=2; c=3; d=4".to_string()));
    // Replacing one keeps its place among its equals.
    jar.store("h.com", "/x/y", false, NOW + 2, &["b=two"]);
    assert_eq!(jar.cookie_header("h.com", "/x/y", false, NOW + 2), Some("deep=1; a=1; b=two; c=3; d=4".to_string()));
}

#[test]
fn an_expiry_that_would_pass_the_clock_saturates_instead_of_wrapping() {
    // A `Max-Age` so large that the clock cannot hold the sum leaves the
    // cookie alive, rather than making it expire at once by wrapping round.
    let late = u64::MAX - 10;
    let mut jar = new_jar();
    jar.store("h.com", "/", false, late, &["sid=abc; Max-Age=100"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookies()[0].expires, Some(u64::MAX));
    assert_eq!(jar.cookie_header("h.com", "/", false, late), Some("sid=abc".to_string()));
    // The last second it can name is the one it ends at.
    assert_eq!(jar.cookie_header("h.com", "/", false, u64::MAX), None);
    let mut jar = new_jar();
    jar.store("h.com", "/", false, late, &["sid=abc; Max-Age=9223372036854775807"]);
    assert_eq!(jar.cookies()[0].expires, Some(u64::MAX));
}

#[test]
fn a_cookie_that_has_expired_evicts_nothing_else_when_it_arrives() {
    // `Max-Age=0` deletes the cookie of the same name, domain and path, and
    // leaves the others alone: it is no cookie to store.
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["a=1", "b=2"]);
    jar.store("h.com", "/", false, NOW + 1, &["a=; Max-Age=0"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookies()[0].name, "b");
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW + 1), Some("b=2".to_string()));
    // A cookie that is deleted before it is stored evicts nothing at all,
    // even at a limit of one.
    let mut jar = Jar::new(Limits { per_host: 1, total: 1 });
    jar.store("h.com", "/", false, NOW, &["keep=1"]);
    jar.store("h.com", "/", false, NOW, &["gone=; Max-Age=-1"]);
    assert_eq!(jar.cookies().len(), 1);
    assert_eq!(jar.cookie_header("h.com", "/", false, NOW), Some("keep=1".to_string()));
}

#[test]
fn every_field_of_a_cookie_is_written_down_as_stored() {
    let mut jar = new_jar();
    jar.store("WWW.Example.COM", "/a/b?q=1", true, NOW, &["sid=abc; Domain=.EXAMPLE.com; Path=/x; Secure; Max-Age=60"]);
    let cookie: &Cookie = &jar.cookies()[0];
    assert_eq!(cookie.name, "sid");
    assert_eq!(cookie.value, "abc");
    assert_eq!(cookie.domain, "example.com");
    assert!(!cookie.host_only);
    assert_eq!(cookie.path, "/x");
    assert!(cookie.secure);
    assert_eq!(cookie.expires, Some(NOW + 60));
    assert_eq!(cookie.creation, NOW);
    // The query of the request target is no part of the default path.
    let mut jar = new_jar();
    jar.store("h.com", "/a/b?c/d", false, NOW, &["x=1"]);
    assert_eq!(jar.cookies()[0].path, "/a");
    let mut jar = new_jar();
    jar.store("h.com", "/a/b/?c", false, NOW, &["x=1"]);
    assert_eq!(jar.cookies()[0].path, "/a/b");
}

#[test]
fn a_path_attribute_is_kept_as_it_is_when_it_starts_with_a_slash() {
    // RFC 6265bis section 5.2.4: the attribute is the path, as written, when
    // it starts with `/`; white space around it is gone.
    let mut jar = new_jar();
    jar.store("h.com", "/", false, NOW, &["a=1; Path= /x ", "b=2; Path=/", "c=3; Path=/y/z"]);
    let paths: Vec<&str> = jar.cookies().iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["/x", "/", "/y/z"]);
    // A path that does not start with `/` is the default one instead.
    let mut jar = new_jar();
    jar.store("h.com", "/a/b", false, NOW, &["a=1; Path=x", "b=2; Path=?"]);
    for cookie in jar.cookies() {
        assert_eq!(cookie.path, "/a", "{}", cookie.name);
    }
}
