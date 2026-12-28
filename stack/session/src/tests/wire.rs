//! The wire formats: the `Cookie` and `Set-Cookie` fields of RFC 6265 and the
//! server profile of its successor (`draft-ietf-httpbis-rfc6265bis`), the
//! signed value, and strict base64url. Every expected value is worked out from
//! the standard named beside it: RFC 4648 sections 4 and 5, RFC 2104 over the
//! SHA-256 of FIPS 180-4, RFC 9110 section 5.6.2, and bis sections 4.1.1,
//! 4.1.3, 5.5 and 5.6.

use crate::base64url::{self, NotCanonical};
use crate::cookie::{Cookies, Invalid, SameSite, SetCookie, MAX_ATTRIBUTE, MAX_LIFETIME, MAX_PAIR};
use crate::signed::{self, Failure, KeyError, Keys, Policy, Verified, MAX_KEYS, MIN_KEY_LEN};

/// The key every test signs with: 32 bytes, the length of an HMAC-SHA-256 tag
/// (RFC 2104 section 3).
const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

/// 1_000_000 seconds after 1970, which is 0x0000_0000_000f_4240.
const NOW: u64 = 1_000_000;

fn keys() -> Keys {
    Keys::new(&[KEY]).unwrap()
}

fn policy() -> Policy {
    Policy { max_age: 600, leeway: 30 }
}

/// A value for the cookie `sid`, issued at `NOW`, under `KEY`.
fn sign(payload: &[u8]) -> String {
    signed::sign(&keys(), "sid", payload, NOW).unwrap()
}

/// `sign`'s value read back as the cookie `sid` at time `now`.
fn check(value: &str, now: u64) -> Result<Verified, Failure> {
    signed::verify(&keys(), "sid", value, now, &policy())
}

/// The pairs of one `Cookie` field as `name=value`, joined by `|`: no name or
/// value here holds a `|`, so one assertion pins them all, in order.
fn read(field: &str) -> String {
    Cookies::parse(field).pairs().iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<String>>().join("|")
}

// base64url

#[test]
fn base64url_writes_and_reads_the_rfc_4648_alphabet_without_padding() {
    // RFC 4648 section 10: the test vectors, with the `=` of section 3.2 left out.
    for (plain, text) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
        assert_eq!(base64url::encode(plain.as_bytes()), text, "{plain:?}");
        assert_eq!(base64url::decode(text).unwrap(), plain.as_bytes(), "{text:?}");
    }
    // Section 10's last vector, `+/8=` in the plain alphabet: 111110 111111
    // 111100 is index 62 (`-`), 63 (`_`) and 60 (`8`).
    assert_eq!(base64url::encode(&[0xfb, 0xff]), "-_8");
    assert_eq!(base64url::decode("-_8").unwrap(), [0xfb, 0xff]);
    // One byte is two symbols (its top six bits, then the rest), two bytes
    // three, three four; 0xff 0xff 0xff is index 63 four times.
    assert_eq!(base64url::encode(&[0xff]), "_w");
    assert_eq!(base64url::encode(&[0x00]), "AA");
    assert_eq!(base64url::encode(&[0xff, 0xff]), "__8");
    assert_eq!(base64url::encode(&[0xff, 0xff, 0xff]), "____");
    // Four bytes are a group and a remainder, five a group and two bytes.
    assert_eq!(base64url::encode(&[0x00, 0x00, 0x00, 0x00]), "AAAAAA");
    assert_eq!(base64url::encode(&[0x00, 0x00, 0x00, 0x00, 0x00]), "AAAAAAA");
    assert_eq!(base64url::decode("AAAAAAA").unwrap(), [0x00, 0x00, 0x00, 0x00, 0x00]);
}

#[test]
fn base64url_writes_every_byte_value_in_a_group_of_three() {
    // Every value 0..=255, in groups of three bytes; the four symbols are the
    // six-bit groups of the 24 bits, the top one first (section 4).
    for (bytes, text) in [
        ([0u8, 1, 2], "AAEC"), ([3u8, 4, 5], "AwQF"), ([6u8, 7, 8], "BgcI"), ([9u8, 10, 11], "CQoL"), ([12u8, 13, 14], "DA0O"), ([15u8, 16, 17], "DxAR"), ([18u8, 19, 20], "EhMU"),
        ([21u8, 22, 23], "FRYX"), ([24u8, 25, 26], "GBka"), ([27u8, 28, 29], "Gxwd"), ([30u8, 31, 32], "Hh8g"), ([33u8, 34, 35], "ISIj"), ([36u8, 37, 38], "JCUm"), ([39u8, 40, 41], "Jygp"),
        ([42u8, 43, 44], "Kiss"), ([45u8, 46, 47], "LS4v"), ([48u8, 49, 50], "MDEy"), ([51u8, 52, 53], "MzQ1"), ([54u8, 55, 56], "Njc4"), ([57u8, 58, 59], "OTo7"), ([60u8, 61, 62], "PD0-"),
        ([63u8, 64, 65], "P0BB"), ([66u8, 67, 68], "QkNE"), ([69u8, 70, 71], "RUZH"), ([72u8, 73, 74], "SElK"), ([75u8, 76, 77], "S0xN"), ([78u8, 79, 80], "Tk9Q"), ([81u8, 82, 83], "UVJT"),
        ([84u8, 85, 86], "VFVW"), ([87u8, 88, 89], "V1hZ"), ([90u8, 91, 92], "Wltc"), ([93u8, 94, 95], "XV5f"), ([96u8, 97, 98], "YGFi"), ([99u8, 100, 101], "Y2Rl"), ([102u8, 103, 104], "Zmdo"),
        ([105u8, 106, 107], "aWpr"), ([108u8, 109, 110], "bG1u"), ([111u8, 112, 113], "b3Bx"), ([114u8, 115, 116], "cnN0"), ([117u8, 118, 119], "dXZ3"), ([120u8, 121, 122], "eHl6"), ([123u8, 124, 125], "e3x9"),
        ([126u8, 127, 128], "fn-A"), ([129u8, 130, 131], "gYKD"), ([132u8, 133, 134], "hIWG"), ([135u8, 136, 137], "h4iJ"), ([138u8, 139, 140], "iouM"), ([141u8, 142, 143], "jY6P"), ([144u8, 145, 146], "kJGS"),
        ([147u8, 148, 149], "k5SV"), ([150u8, 151, 152], "lpeY"), ([153u8, 154, 155], "mZqb"), ([156u8, 157, 158], "nJ2e"), ([159u8, 160, 161], "n6Ch"), ([162u8, 163, 164], "oqOk"), ([165u8, 166, 167], "paan"),
        ([168u8, 169, 170], "qKmq"), ([171u8, 172, 173], "q6yt"), ([174u8, 175, 176], "rq-w"), ([177u8, 178, 179], "sbKz"), ([180u8, 181, 182], "tLW2"), ([183u8, 184, 185], "t7i5"), ([186u8, 187, 188], "uru8"),
        ([189u8, 190, 191], "vb6_"), ([192u8, 193, 194], "wMHC"), ([195u8, 196, 197], "w8TF"), ([198u8, 199, 200], "xsfI"), ([201u8, 202, 203], "ycrL"), ([204u8, 205, 206], "zM3O"), ([207u8, 208, 209], "z9DR"),
        ([210u8, 211, 212], "0tPU"), ([213u8, 214, 215], "1dbX"), ([216u8, 217, 218], "2Nna"), ([219u8, 220, 221], "29zd"), ([222u8, 223, 224], "3t_g"), ([225u8, 226, 227], "4eLj"), ([228u8, 229, 230], "5OXm"),
        ([231u8, 232, 233], "5-jp"), ([234u8, 235, 236], "6uvs"), ([237u8, 238, 239], "7e7v"), ([240u8, 241, 242], "8PHy"), ([243u8, 244, 245], "8_T1"), ([246u8, 247, 248], "9vf4"), ([249u8, 250, 251], "-fr7"),
        ([252u8, 253, 254], "_P3-"), ([255u8, 0, 1], "_wAB"),
    ] {
        assert_eq!(base64url::encode(&bytes), text, "{bytes:?}");
        assert_eq!(base64url::decode(text), Ok(bytes.to_vec()), "{text}");
    }
}

#[test]
fn base64url_refuses_the_padded_form_and_the_plain_alphabet() {
    // Section 3.2's `=` is not written, so it is not read anywhere: at the end,
    // in the middle, or alone.
    for padded in ["Zg==", "Zg=", "Zm8=", "Zm9vYg==", "AA=A", "Z=gv", "===="] {
        assert_eq!(base64url::decode(padded), Err(NotCanonical), "{padded:?}");
    }
    // Section 5's `+` and `/` are `-` and `_` here, and the padding-free form
    // is the form there is: one byte of 0xff is `_w`.
    assert_eq!(base64url::decode("/w"), Err(NotCanonical));
    assert_eq!(base64url::decode("+w"), Err(NotCanonical));
    assert_eq!(base64url::decode("_w"), Ok(vec![0xff]));
    assert_eq!(base64url::decode("Zg"), Ok(vec![0x66]));
    assert_eq!(base64url::decode(""), Ok(Vec::new()));
}

#[test]
fn base64url_refuses_a_character_outside_the_alphabet() {
    for bad in [" Zg", "Zg ", "Zg\n", "Zg\r", "Zm\t9", "Zg!x", "Zg.x", "Zg\\x", "Zgé"] {
        assert_eq!(base64url::decode(bad), Err(NotCanonical), "{bad:?}");
    }
    // The same text without the stranger is read: `Zg` is `f`.
    assert_eq!(base64url::decode("Zg"), Ok(vec![0x66]));
}

#[test]
fn base64url_refuses_a_length_that_leaves_one_leftover_symbol() {
    // Section 3.5: one symbol carries six bits, which is not a whole byte.
    for bad in ["A", "-", "_", "AAAAA", "AAAAAAAAA", "Zm9vY"] {
        assert_eq!(base64url::decode(bad), Err(NotCanonical), "{bad:?}");
    }
    // 0, 2, 3, 4, 6, 7 and 8 symbols are lengths of a spelling: 3, 2 and 1
    // bytes at a time, the last with its spare bits zero.
    for (ok, bytes) in [("", 0), ("AA", 1), ("AAA", 2), ("AAAA", 3), ("AAAAAA", 4), ("AAAAAAA", 5), ("AAAAAAAA", 6)] {
        assert_eq!(base64url::decode(ok).unwrap(), vec![0u8; bytes], "{ok:?}");
    }
}

#[test]
fn base64url_refuses_a_last_character_whose_spare_bits_are_not_zero() {
    // Section 3.5: the bits past the last whole byte are zero, so that every
    // byte string has exactly one spelling.
    assert_eq!(base64url::decode("AB"), Err(NotCanonical)); // 000000 000001
    assert_eq!(base64url::decode("AA"), Ok(vec![0x00]));
    assert_eq!(base64url::decode("AAB"), Err(NotCanonical)); // 000000 000000 000001
    assert_eq!(base64url::decode("AAA"), Ok(vec![0x00, 0x00]));
    // A group of four symbols has no spare bits, so all of it is read.
    assert_eq!(base64url::decode("AAAB"), Ok(vec![0x00, 0x00, 0x01]));
    assert_eq!(base64url::decode("AAAE"), Ok(vec![0x00, 0x00, 0x04]));
}

// reading Cookie

#[test]
fn a_cookie_field_is_read_as_pairs_with_an_optional_space() {
    assert_eq!(read("a=1"), "a=1");
    assert_eq!(read("a=1; b=2; c=3"), "a=1|b=2|c=3");
    // bis section 4.1.1: the space after `;` is not required, and spaces and
    // tabs around a name and a value are dropped.
    assert_eq!(read("a=1;b=2;c=3"), "a=1|b=2|c=3");
    assert_eq!(read(" a = 1 ;\tb\t=\t2\t"), "a=1|b=2");
    // Nothing between two separators is nothing, not an empty pair.
    assert_eq!(read(";;a=1;;"), "a=1");
    assert_eq!(read(""), "");
    assert_eq!(read("   "), "");
    // A name sent twice is kept twice, in the order sent (RFC 6265 section 5.4
    // puts the longest path first, so `get` is the first one here).
    let twice = Cookies::parse("sid=one; x=y; sid=two; sid=three");
    assert_eq!((twice.get("sid"), twice.all("sid")), (Some("one"), vec!["one", "two", "three"]));
    assert_eq!((twice.pairs().len(), twice.get("SID"), twice.all("nope")), (4, None, Vec::<&str>::new()));
}

#[test]
fn a_pair_without_an_equals_sign_or_with_an_empty_name_is_left_out() {
    assert_eq!(read("novalue; a=1"), "a=1");
    assert_eq!(read("=1; a=1"), "a=1");
    assert_eq!(read("=; a=1"), "a=1");
    // A name has to be a token (RFC 9110 section 5.6.2): a space or a bracket
    // is not in it, and `$` is.
    assert_eq!(read("a b=1; a(b)=1; a=1"), "a=1");
    // An empty value is a value: bis section 4.1.1 allows zero cookie octets.
    assert_eq!(read("f="), "f=");
    let cookies = Cookies::parse("f=; a=1");
    assert_eq!((cookies.get("f"), cookies.get(""), cookies.get("novalue")), (Some(""), None, None));
}

#[test]
fn a_value_keeps_an_inner_equals_sign_and_the_quotes_around_it() {
    // The name ends at the first `=`, so everything after it is the value.
    assert_eq!(read("a=b=c"), "a=b=c");
    assert_eq!(Cookies::parse("a==x=").get("a"), Some("=x="));
    // bis section 4.1.1: the quotes are part of the value.
    assert_eq!(read("a=\"x\""), "a=\"x\"");
    assert_eq!(read("a=\"\""), "a=\"\"");
    // A space inside the quotes is not a cookie octet, and neither is a quote
    // on its own: `"x y"`, `"` and `"x` all leave the pair out.
    assert_eq!(read("a=\"x y\""), "");
    assert_eq!(read("a=\""), "");
    assert_eq!(read("a=\"x"), "");
}

#[test]
fn a_name_that_begins_with_a_dollar_sign_is_read_like_any_other() {
    // `$` is a token byte (RFC 9110 section 5.6.2), so `$Version=1` is a pair
    // with a name: nothing here drops the RFC 2965 attribute names.
    assert_eq!(read("$Version=1; a=2; $Path=/p; $Domain=example.com"), "$Version=1|a=2|$Path=/p|$Domain=example.com");
    let cookies = Cookies::parse("$Version=1; sid=abc");
    assert_eq!(cookies.get("sid"), Some("abc"));
    assert_eq!((cookies.all("$Version"), cookies.all("Version")), (vec!["1"], Vec::<&str>::new()));
}

#[test]
fn a_value_outside_the_cookie_octets_leaves_its_pair_out() {
    for (field, why) in [("a=x y", "a space"), ("a=x,y", "a comma"), ("a=x\\y", "a backslash"), ("a=x\"y", "a stray quote"), ("a=x\u{1}y", "a control byte"), ("a=x\u{7f}y", "DELETE"), ("a=caf\u{e9}", "a byte over 127")] {
        assert_eq!(read(field), "", "{why}");
    }
    // The octets at both ends of each range are read: 0x21, 0x23, 0x2b, 0x3a,
    // 0x3c, 0x5b, 0x5d and 0x7e.
    assert_eq!(read("a=!#+:<[}^~"), "a=!#+:<[}^~");
    assert_eq!(read("a=x\u{20}y; b=2"), "b=2");
}

#[test]
fn a_pair_of_max_pair_bytes_is_read_and_one_more_is_not() {
    // bis section 5.6: four thousand and ninety-six bytes for the name and the
    // value together, so `e=` and 4095 cookie octets are still a pair.
    let at_the_limit = format!("e={}", "v".repeat(MAX_PAIR - 1));
    assert_eq!(Cookies::parse(&at_the_limit).get("e").map(str::len), Some(MAX_PAIR - 1));
    let over = format!("e={}", "v".repeat(MAX_PAIR));
    assert_eq!(Cookies::parse(&over).pairs().len(), 0);
    // The rest of the field is read, and the long pair is all that is lost.
    assert_eq!(read(&format!("a=1; {over}; b=2")), "a=1|b=2");
    assert_eq!(read(&format!("{at_the_limit}; b=2")).len(), MAX_PAIR + 5);
}

#[test]
fn a_field_cut_at_every_position_reads_the_pairs_it_holds() {
    let field = "a=1; b=2; c=3";
    // Cuts 0 and 1 hold no pair; 2 spells `a=` with no value yet; 3 to 6 hold
    // `a=1`; 7 holds `a=1` and `b=`; 8 to 11 hold `a=1` and `b=2`; 12 adds `c=`.
    let up_to: [&str; 14] = ["", "", "a=", "a=1", "a=1", "a=1", "a=1", "a=1|b=", "a=1|b=2", "a=1|b=2", "a=1|b=2", "a=1|b=2", "a=1|b=2|c=", "a=1|b=2|c=3"];
    for (cut, want) in up_to.iter().enumerate() {
        assert_eq!(read(&field[..cut]), *want, "cut at {cut}");
    }
    assert_eq!(read(field), "a=1|b=2|c=3");
}

#[test]
fn what_is_read_written_as_one_field_is_read_again_the_same() {
    let field = "a=1; sid=x.y-z_9; quote=\"v\"; empty=; inner=a=b; $Version=1";
    let cookies = Cookies::parse(field);
    let written: Vec<String> = cookies.pairs().iter().map(|(name, value)| format!("{name}={value}")).collect();
    assert_eq!(written.join("; "), field);
    assert_eq!(Cookies::parse(&written.join("; ")).pairs(), cookies.pairs());
}

// writing Set-Cookie

#[test]
fn a_plain_cookie_carries_the_safe_defaults() {
    // bis section 4.1.3: `Path=/`, `Secure`, `HttpOnly`, `SameSite=Lax`, and no
    // `Domain`, which keeps the cookie to the host that set it.
    assert_eq!(SetCookie::new("sid", "abc").build().unwrap(), "sid=abc; Path=/; Secure; HttpOnly; SameSite=Lax");
    // The setters take a copy, so the value they started from is unchanged.
    let plain = SetCookie::new("sid", "abc");
    let aged = plain.clone().max_age(60);
    assert_eq!((plain.build().unwrap(), aged.build().unwrap()), ("sid=abc; Path=/; Secure; HttpOnly; SameSite=Lax".to_string(), "sid=abc; Max-Age=60; Path=/; Secure; HttpOnly; SameSite=Lax".to_string()));
    // A deleted cookie is that cookie with no value and a lifetime of nought.
    assert_eq!(SetCookie::delete("sid").build().unwrap(), "sid=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax");
}

#[test]
fn the_field_holds_exactly_the_attributes_the_module_writes() {
    let field = SetCookie::new("sid", "abc").max_age(86_400).path("/app").domain("example.com").same_site(SameSite::Strict).build().unwrap();
    assert_eq!(field, "sid=abc; Max-Age=86400; Path=/app; Domain=example.com; Secure; HttpOnly; SameSite=Strict");
    // No `Expires` (there is no date to get wrong) and no `Partitioned`.
    assert_eq!(field.split("; ").skip(1).map(|part| part.split('=').next().unwrap_or(part)).collect::<Vec<&str>>(), ["Max-Age", "Path", "Domain", "Secure", "HttpOnly", "SameSite"]);
}

#[test]
fn each_same_site_value_is_written_in_full() {
    for (same_site, text) in [(SameSite::Strict, "Strict"), (SameSite::Lax, "Lax"), (SameSite::None, "None")] {
        assert_eq!(SetCookie::new("a", "b").same_site(same_site).build().unwrap(), format!("a=b; Path=/; Secure; HttpOnly; SameSite={text}"));
    }
    // Turning `Secure` or `HttpOnly` off leaves the rest of the defaults alone.
    assert_eq!(SetCookie::new("a", "b").secure(false).build().unwrap(), "a=b; Path=/; HttpOnly; SameSite=Lax");
}

#[test]
fn the_lifetime_is_max_age_in_seconds_at_most_four_hundred_days() {
    // bis section 5.5: four hundred days is 34_560_000 seconds.
    assert_eq!(MAX_LIFETIME, 34_560_000);
    assert_eq!(SetCookie::new("a", "b").max_age(0).build().unwrap(), "a=b; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax");
    assert_eq!(SetCookie::new("a", "b").max_age(1).build().unwrap(), "a=b; Max-Age=1; Path=/; Secure; HttpOnly; SameSite=Lax");
    assert_eq!(SetCookie::new("a", "b").max_age(MAX_LIFETIME).build().unwrap(), "a=b; Max-Age=34560000; Path=/; Secure; HttpOnly; SameSite=Lax");
    assert_eq!(SetCookie::new("a", "b").max_age(MAX_LIFETIME + 1).build(), Err(Invalid::MaxAge));
    assert_eq!(SetCookie::new("a", "b").max_age(u64::MAX).build(), Err(Invalid::MaxAge));
}

#[test]
fn a_name_that_is_not_a_token_is_refused() {
    // RFC 9110 section 5.6.2: letters, digits and `!#$%&'*+-.^_`|~`.
    for name in ["", "a b", "a=b", "a;b", "a\"b", "a(b)", "a)b", "a\tb", "caf\u{e9}", "a/b", "a:b", "a]b", "a@b", "a,b"] {
        assert_eq!(SetCookie::new(name, "v").build(), Err(Invalid::Name), "{name:?}");
    }
    assert_eq!(SetCookie::new("!#$%&'*+-.^_`|~azAZ09", "v").build().unwrap(), "!#$%&'*+-.^_`|~azAZ09=v; Path=/; Secure; HttpOnly; SameSite=Lax");
}

#[test]
fn a_value_outside_the_cookie_octets_is_refused() {
    for value in ["a b", "a,b", "a\\b", "a;b", "a\"b", "a\u{1}b", "a\u{0}b", "a\u{7f}b", "caf\u{e9}", "v\r\nSet-Cookie: x=y"] {
        assert_eq!(SetCookie::new("n", value).build(), Err(Invalid::Value), "{value:?}");
    }
    // A quoted value is the octets between the quotes, so a space inside them
    // is still refused, and a quote on its own too.
    assert_eq!(SetCookie::new("n", "\"a b\"").build(), Err(Invalid::Value));
    assert_eq!(SetCookie::new("n", "\"").build(), Err(Invalid::Value));
    assert_eq!(SetCookie::new("n", "\"ab\"").build().unwrap(), "n=\"ab\"; Path=/; Secure; HttpOnly; SameSite=Lax");
    assert_eq!(SetCookie::new("n", "").build().unwrap(), "n=; Path=/; Secure; HttpOnly; SameSite=Lax");
}

#[test]
fn a_name_and_value_over_the_pair_limit_are_refused() {
    // bis section 5.6: 4096 bytes for the name and the value together; the
    // attributes are not counted, so the field of 4096 + 41 is written.
    assert_eq!(SetCookie::new("n", &"v".repeat(MAX_PAIR - 1)).build().unwrap().len(), MAX_PAIR + 41);
    assert_eq!(SetCookie::new("n", &"v".repeat(MAX_PAIR)).build(), Err(Invalid::TooLong));
    // A name of 4096 bytes with no value is at the limit as well.
    assert!(SetCookie::new(&"n".repeat(MAX_PAIR), "").build().is_ok());
    assert_eq!(SetCookie::new(&"n".repeat(MAX_PAIR + 1), "").build(), Err(Invalid::TooLong));
}

#[test]
fn a_path_that_is_not_writable_is_refused() {
    for path in ["", "x", "/a;b", "/a\u{1}b", "/a\rb", "/a\u{7f}b", "/caf\u{e9}", "/a "] {
        assert_eq!(SetCookie::new("n", "v").path(path).build(), Err(Invalid::Path), "{path:?}");
    }
    // A space is a path byte except at the end, where it could run into the
    // next attribute.
    assert_eq!(SetCookie::new("n", "v").path("/a b").build().unwrap(), "n=v; Path=/a b; Secure; HttpOnly; SameSite=Lax");
    // bis section 5.6: an attribute value takes at most MAX_ATTRIBUTE bytes,
    // and `n=v; Path=` with the three flags after it takes 42 more.
    let longest = format!("/{}", "p".repeat(MAX_ATTRIBUTE - 1));
    assert_eq!(SetCookie::new("n", "v").path(&longest).build().unwrap().len(), MAX_ATTRIBUTE + 42);
    assert_eq!(SetCookie::new("n", "v").path(&format!("{longest}p")).build(), Err(Invalid::Path));
}

#[test]
fn a_domain_that_is_not_a_plain_host_name_is_refused() {
    // RFC 1123 section 2.1: dot separated labels of letters, digits and
    // hyphens, none empty, none over 63 bytes, none starting or ending with a
    // hyphen; and no leading dot.
    for domain in ["", ".example.com", "a..com", "-a.com", "a-.com", "a_b.com", "a b.com", "caf\u{e9}.com", "example.com.", "a.com;"] {
        assert_eq!(SetCookie::new("n", "v").domain(domain).build(), Err(Invalid::Domain), "{domain:?}");
    }
    let label63 = "d".repeat(63);
    assert_eq!(SetCookie::new("n", "v").domain(&label63).build().unwrap(), format!("n=v; Path=/; Domain={label63}; Secure; HttpOnly; SameSite=Lax"));
    assert_eq!(SetCookie::new("n", "v").domain(&"d".repeat(64)).build(), Err(Invalid::Domain));
    // 63 + 1 + 63 + 1 + 63 + 1 + 61 is the longest host name, 253 bytes, and
    // letter case is not a fault.
    let longest = format!("{label63}.{label63}.{label63}.{}", "d".repeat(61));
    assert_eq!(longest.len(), 253);
    assert!(SetCookie::new("n", "v").domain(&longest).build().is_ok() && SetCookie::new("n", "v").domain("Example.COM").build().is_ok());
    assert_eq!(SetCookie::new("n", "v").domain(&format!("{longest}d")).build(), Err(Invalid::Domain));
}

#[test]
fn the_secure_and_host_prefixes_are_written_only_with_what_they_promise() {
    // bis section 4.1.3: the prefixes are matched without regard to case.
    for name in ["__Secure-sid", "__SECURE-sid", "__secure-sid"] {
        assert_eq!(SetCookie::new(name, "v").domain("example.com").build().unwrap(), format!("{name}=v; Path=/; Domain=example.com; Secure; HttpOnly; SameSite=Lax"));
        assert_eq!(SetCookie::new(name, "v").secure(false).build(), Err(Invalid::Prefix));
    }
    for name in ["__Host-sid", "__HOST-sid", "__host-sid"] {
        assert_eq!(SetCookie::new(name, "v").build().unwrap(), format!("{name}=v; Path=/; Secure; HttpOnly; SameSite=Lax"));
        assert_eq!(SetCookie::new(name, "v").secure(false).build(), Err(Invalid::Prefix));
        assert_eq!(SetCookie::new(name, "v").domain("example.com").build(), Err(Invalid::Prefix));
        assert_eq!(SetCookie::new(name, "v").path("/app").build(), Err(Invalid::Prefix));
        // `Path=/` written by hand is what the default already is.
        assert!(SetCookie::new(name, "v").path("/").build().is_ok());
    }
    // Only a prefix at the start of a name is a prefix.
    assert_eq!(SetCookie::new("x__Host-sid", "v").path("/app").secure(false).build().unwrap(), "x__Host-sid=v; Path=/app; HttpOnly; SameSite=Lax");
}

#[test]
fn same_site_none_without_secure_is_refused() {
    assert_eq!(SetCookie::new("a", "b").secure(false).same_site(SameSite::None).build(), Err(Invalid::SameSiteNone));
    assert_eq!(SetCookie::new("a", "b").same_site(SameSite::None).build().unwrap(), "a=b; Path=/; Secure; HttpOnly; SameSite=None");
    // `Strict` and `Lax` do not need `Secure`, which leaves the `HttpOnly` default in place.
    assert_eq!(SetCookie::new("a", "b").secure(false).same_site(SameSite::Strict).build().unwrap(), "a=b; Path=/; HttpOnly; SameSite=Strict");
}

// the signed value

#[test]
fn a_signed_value_is_the_exact_text_the_format_gives() {
    // issued || payload at NOW is 00 00 00 00 00 0f 42 40 then "user=42", which
    // RFC 4648 section 5 spells AAAAAAAPQkB1c2VyPTQy. The mac is HMAC-SHA-256
    // (RFC 2104) over "rattle-session/v1\0", 00 00 00 0a, "__Host-sid" and
    // those fifteen bytes: 47 bytes, tag 750d223f...9f30d768.
    let value = signed::sign(&keys(), "__Host-sid", b"user=42", NOW).unwrap();
    assert_eq!(value, "AAAAAAAPQkB1c2VyPTQy.dQ0iP2Ov46363KCrlGX2-rb7MYYKHcY3_TGX0p8w12g");
    assert_eq!(value.len(), 20 + 1 + 43);
    // An empty payload at time nought: eight zero bytes, eleven symbols, and
    // the same rule over another time and another name.
    assert_eq!(signed::sign(&keys(), "sid", b"", 0).unwrap(), "AAAAAAAAAAA.-5mCvp8hyibFd7gPpltMzCE2AGTJghTluuFkBCGmI6s");
    // u64::MAX is eight bytes of 0xff: ten `_` and then `_8`.
    assert_eq!(&signed::sign(&keys(), "sid", b"", u64::MAX).unwrap()[..11], "__________8");
}

#[test]
fn a_signed_value_gives_back_its_payload_and_the_time_it_was_issued() {
    for payload in [&b""[..], b"user=42", &[0u8, 59, 61, 255][..]] {
        let ok = check(&sign(payload), NOW).unwrap();
        assert_eq!(ok.payload, payload);
        assert_eq!((ok.issued, ok.key, ok.stale_key()), (NOW, 0, false));
        // The text is a cookie value as it stands, so it can go on the wire.
        assert!(SetCookie::new("sid", &sign(payload)).build().is_ok());
    }
    // The same name, payload and time sign the same way; a second later does not.
    assert_eq!(sign(b"x"), sign(b"x"));
    assert_ne!(sign(b"x"), signed::sign(&keys(), "sid", b"x", NOW + 1).unwrap());
}

#[test]
fn a_signature_that_is_one_bit_wrong_is_refused() {
    let value = sign(b"user=42");
    let (body, mac) = value.split_once('.').unwrap();
    let wrong = |text: &str, at: usize| -> String { let mut c: Vec<char> = text.chars().collect(); c[at] = if c[at] == 'A' { 'B' } else { 'A' }; c.into_iter().collect() };
    // The body: the first symbol, the second and the last; the signature: the
    // first, one in the middle, and the last, whose two spare bits are in the
    // way as well.
    for at in [0, 1, body.len() - 1] {
        assert_eq!(check(&format!("{}.{mac}", wrong(body, at)), NOW), Err(Failure::Invalid), "body at {at}");
    }
    for at in [0, 21, mac.len() - 1] {
        assert_eq!(check(&format!("{body}.{}", wrong(mac, at)), NOW), Err(Failure::Invalid), "mac at {at}");
    }
    assert!(check(&value, NOW).is_ok());
}

#[test]
fn a_payload_or_a_time_that_was_changed_is_refused() {
    let value = sign(b"user=42");
    let (body, mac) = value.split_once('.').unwrap();
    let mut changed = base64url::decode(body).unwrap();
    // "user=42" is the seven bytes after the eight of the time.
    changed[8] = b'3';
    assert_eq!(check(&format!("{}.{mac}", base64url::encode(&changed)), NOW), Err(Failure::Invalid));
    // A payload one byte longer, with the same signature, is refused too.
    changed.push(b'!');
    assert_eq!(check(&format!("{}.{mac}", base64url::encode(&changed)), NOW), Err(Failure::Invalid));
    // The time is under the mac as well: NOW 0x0f4240 with its last byte 0x41
    // is one second later, which the 30 seconds of leeway would allow.
    let mut later = base64url::decode(body).unwrap();
    later[7] = 0x41;
    assert_eq!(later, [0, 0, 0, 0, 0, 0x0f, 0x42, 0x41, b'u', b's', b'e', b'r', b'=', b'4', b'2']);
    assert_eq!(check(&format!("{}.{mac}", base64url::encode(&later)), NOW), Err(Failure::Invalid));
}

#[test]
fn a_value_cut_at_every_position_is_refused() {
    let value = sign(b"user=42");
    // Every prefix, from nothing to all but the last symbol.
    for cut in 0..value.len() {
        assert_eq!(check(&value[..cut], NOW), Err(Failure::Invalid), "cut at {cut}");
    }
    assert!(check(&value, NOW).is_ok());
    // Every tail: after the dot there is no dot to split at, and before it the
    // body is short of what the signature covers.
    for cut in 1..=value.len() {
        assert_eq!(check(&value[cut..], NOW), Err(Failure::Invalid), "tail at {cut}");
    }
}

#[test]
fn a_value_that_is_not_the_signed_format_is_invalid() {
    let value = sign(b"user=42");
    let (body, mac) = value.split_once('.').unwrap();
    for bad in [
        String::new(), ".".to_string(), body.to_string(), format!("{body}."), format!(".{mac}"), format!("{body}.{mac}."), format!("{body}.{mac}{mac}"),
        // A signature of 31 or 33 bytes, a body of 7, and the separators that
        // are not a dot.
        format!("{body}.{}", base64url::encode(&[0u8; 31])), format!("{body}.{}", base64url::encode(&[0u8; 33])), format!("{}.{mac}", base64url::encode(&[0u8; 7])),
        format!("{body}={mac}"), format!("{body}.{mac}="), format!("\"{value}\""), format!(" {value}"), format!("{body}.{mac}\u{e9}"),
        format!("{}{mac}", "x".repeat(MAX_PAIR)),
    ] {
        assert_eq!(check(&bad, NOW), Err(Failure::Invalid), "{bad:?}");
    }
}

#[test]
fn an_absent_cookie_is_absent_and_a_name_sent_twice_is_invalid() {
    let value = sign(b"x");
    let session = |field: &str| signed::read(&keys(), "sid", &Cookies::parse(field), NOW, &policy());
    assert_eq!(session(&format!("sid={value}")).unwrap().payload, b"x");
    // No cookie at all, and no cookie of that name.
    assert_eq!((session(""), session("theme=dark; lang=en")), (Err(Failure::Absent), Err(Failure::Absent)));
    // A second cookie of the same name is another site's choice: never the
    // first, never the last. A pair that is not well formed is not one.
    assert_eq!(session(&format!("sid={value}; sid={value}")), Err(Failure::Invalid));
    assert_eq!(session(&format!("sid={value}; sid=a b")).unwrap().payload, b"x");
    assert_eq!(signed::read(&keys(), "__Host-sid", &Cookies::parse(&format!("__Host-sid={value}")), NOW, &policy()), Err(Failure::Invalid));
}

#[test]
fn a_value_from_the_future_is_invalid_beyond_the_leeway() {
    let value = sign(b"x");
    // Leeway goes forward only: 30 seconds ahead is still good, 31 is not.
    assert!(check(&value, NOW - 30).is_ok());
    assert_eq!((check(&value, NOW - 31), check(&value, 0)), (Err(Failure::Invalid), Err(Failure::Invalid)));
    // With no leeway, one second ahead is already refused.
    let none = Policy { max_age: 600, leeway: 0 };
    assert_eq!(signed::verify(&keys(), "sid", &value, NOW - 1, &none), Err(Failure::Invalid));
    assert!(signed::verify(&keys(), "sid", &value, NOW, &none).is_ok());
    assert_eq!(Policy::new(600), Policy { max_age: 600, leeway: 30 });
    // Leeway does not stretch max_age.
    assert_eq!(check(&value, NOW + 601), Err(Failure::Expired));
}

#[test]
fn a_value_expires_after_max_age_and_only_a_genuine_one_says_so() {
    let value = sign(b"x");
    // `now > issued + max_age` is the rule, so the last second is still good.
    assert!(check(&value, NOW + 600).is_ok());
    assert_eq!(check(&value, NOW + 601), Err(Failure::Expired));
    // A lifetime of nought lasts the second it was issued in.
    let zero = Policy { max_age: 0, leeway: 0 };
    assert!(signed::verify(&keys(), "sid", &value, NOW, &zero).is_ok());
    assert_eq!(signed::verify(&keys(), "sid", &value, NOW + 1, &zero), Err(Failure::Expired));
    // Only a value we signed gets to say `Expired`, and a time near the top of
    // the range does not wrap.
    let forged = signed::sign(&Keys::new(&[&[9u8; 32]]).unwrap(), "sid", b"x", NOW).unwrap();
    assert_eq!(check(&forged, NOW + 601), Err(Failure::Invalid));
    assert!(check(&signed::sign(&keys(), "sid", b"x", u64::MAX).unwrap(), u64::MAX).is_ok());
}

#[test]
fn keys_rotate_the_first_key_signs_and_every_key_verifies() {
    let old = [1u8; 32];
    let new = [2u8; 40];
    let before = signed::sign(&Keys::new(&[&old]).unwrap(), "sid", b"x", NOW).unwrap();
    let rotated = Keys::new(&[&new, &old]).unwrap();
    let ok = signed::verify(&rotated, "sid", &before, NOW, &policy()).unwrap();
    assert_eq!((ok.key, ok.stale_key()), (1, true));
    // The first key signs, and only its values are free of `stale_key`.
    let after = signed::sign(&rotated, "sid", b"x", NOW).unwrap();
    assert_ne!(after, before);
    assert_eq!(signed::verify(&rotated, "sid", &after, NOW, &policy()).unwrap().key, 0);
    // Dropping the old key drops the values it signed, and a key we never had
    // never verifies.
    let only_new = Keys::new(&[&new]).unwrap();
    assert_eq!(signed::verify(&only_new, "sid", &before, NOW, &policy()), Err(Failure::Invalid));
    assert!(signed::verify(&only_new, "sid", &after, NOW, &policy()).is_ok());
    let stranger = signed::sign(&Keys::new(&[&[3u8; 32]]).unwrap(), "sid", b"x", NOW).unwrap();
    assert_eq!(signed::verify(&rotated, "sid", &stranger, NOW, &policy()), Err(Failure::Invalid));
}

#[test]
fn a_key_shorter_than_the_tag_and_a_list_over_eight_are_refused() {
    // RFC 2104 section 3: a key under the length of the mac is weaker than it,
    // and the index in the list is counted from zero.
    assert_eq!(Keys::new(&[]).err(), Some(KeyError::Count));
    let nine = [&[0u8; 32][..]; 9];
    assert_eq!(Keys::new(&nine).err(), Some(KeyError::Count));
    assert!(Keys::new(&nine[..MAX_KEYS]).is_ok());
    assert_eq!(MIN_KEY_LEN, 32);
    assert_eq!(Keys::new(&[&[0u8; MIN_KEY_LEN - 1]]).err(), Some(KeyError::TooShort(0)));
    assert!(Keys::new(&[&[0u8; MIN_KEY_LEN]]).is_ok());
    assert_eq!(Keys::new(&[&[1u8; 32], &[2u8; 32], &[0u8; 31]]).err(), Some(KeyError::TooShort(2)));
    assert_eq!(Keys::new(&[&[], &[1u8; 32]]).err(), Some(KeyError::TooShort(0)));
}

#[test]
fn a_value_that_would_not_fit_in_a_cookie_is_not_signed() {
    // The field is name + base64url(8 + payload) + "." + base64url(32). A name
    // of 10 bytes and a mac text of 43 leave 4096 - 10 - 1 - 43 = 4042 for the
    // body text: 3031 bytes of body, so 3023 of payload, since 3031 = 3 * 1010
    // + 1 is spelled in 1010 * 4 + 2 symbols.
    let value = signed::sign(&keys(), "__Host-sid", &vec![1u8; 3023], NOW).unwrap();
    assert_eq!(value.len(), 4042 + 1 + 43);
    assert_eq!("__Host-sid".len() + value.len(), MAX_PAIR);
    assert!(SetCookie::new("__Host-sid", &value).build().is_ok());
    // One byte more is 4097, and no name at all is refused before signing.
    assert_eq!(signed::sign(&keys(), "__Host-sid", &vec![1u8; 3024], NOW), Err(Invalid::TooLong));
    assert_eq!(signed::sign(&keys(), "", b"x", NOW), Err(Invalid::TooLong));
}

#[test]
fn issue_writes_a_cookie_that_reads_back() {
    let field = signed::issue(&keys(), "__Host-sid", b"user=42", NOW, &policy()).unwrap().build().unwrap();
    assert_eq!(field, "__Host-sid=AAAAAAAPQkB1c2VyPTQy.dQ0iP2Ov46363KCrlGX2-rb7MYYKHcY3_TGX0p8w12g; Max-Age=600; Path=/; Secure; HttpOnly; SameSite=Lax");
    // The value in the field is a session for the name it was issued under.
    let value = field.strip_prefix("__Host-sid=").unwrap().split(';').next().unwrap();
    assert_eq!(signed::read(&keys(), "__Host-sid", &Cookies::parse(&format!("__Host-sid={value}")), NOW, &policy()).unwrap().payload, b"user=42");
    assert_eq!(signed::read(&keys(), "sid", &Cookies::parse(&format!("sid={value}")), NOW, &policy()), Err(Failure::Invalid));
    // The name and the lifetime are checked by `build`, not by `issue`.
    assert_eq!(signed::issue(&keys(), "bad name", b"x", NOW, &policy()).unwrap().build(), Err(Invalid::Name));
    assert_eq!(signed::issue(&keys(), "sid", b"x", NOW, &Policy::new(MAX_LIFETIME + 1)).unwrap().build(), Err(Invalid::MaxAge));
}
