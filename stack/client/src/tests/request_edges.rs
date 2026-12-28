//! The rest of what the `request` module doc claims: the order of the
//! fields, `Content-Length` for each method, `Expect: 100-continue` only
//! beside a body, the form the pool leaves the connection in, and the
//! absolute-form and `CONNECT` forms a proxy reads.

use crate::proxy::Proxy;
use crate::request::{connect_bytes, Request};
use crate::Error;

fn get(text: &str) -> Request {
    Request::new("GET", text).unwrap_or_else(|e| panic!("{text:?} gave {e:?}"))
}

fn text(request: &Request) -> String {
    String::from_utf8(request.to_bytes()).expect("a request is ASCII and the body")
}

#[test]
fn a_request_writes_its_line_its_host_its_fields_and_its_body_in_that_order() {
    // RFC 9112 section 3: the request line, the fields in the order they were
    // given, the blank line, then the body as it is.
    let request = Request::new("POST", "http://example.com:8080/a/b?x=1")
        .unwrap()
        .header("X-Id", "7")
        .unwrap()
        .header("Accept", "text/plain")
        .unwrap()
        .body(b"hello");
    assert_eq!(
        text(&request),
        "POST /a/b?x=1 HTTP/1.1\r\nHost: example.com:8080\r\nX-Id: 7\r\nAccept: text/plain\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello"
    );
    // A name keeps its case and may come again: the caller's order is kept.
    let twice = get("http://h/").header("X-B", "2").unwrap().header("X-A", "1").unwrap().header("x-b", "3").unwrap();
    assert_eq!(text(&twice), "GET / HTTP/1.1\r\nHost: h\r\nX-B: 2\r\nX-A: 1\r\nx-b: 3\r\nConnection: close\r\n\r\n");
}

#[test]
fn a_field_value_keeps_what_it_was_given_between_two_spaces() {
    // An empty value is written as an empty value, and white space inside it
    // is not tidied: the server compares it as it is.
    let request = get("http://h/").header("X-Empty", "").unwrap().header("X-Space", "  a  b  ").unwrap();
    assert_eq!(text(&request), "GET / HTTP/1.1\r\nHost: h\r\nX-Empty: \r\nX-Space:   a  b  \r\nConnection: close\r\n\r\n");
}

#[test]
fn every_control_byte_and_del_is_refused_in_a_field_value_but_for_tab() {
    // RFC 9110 section 5.5: a field value is visible characters, SP and HTAB.
    // Anything else could end the field or the head.
    for byte in 0u8..=0x7f {
        let value = String::from_utf8(vec![b'a', byte, b'b']).expect("ASCII");
        let accepted = matches!(byte, b'\t') || (0x20..=0x7e).contains(&byte);
        let result = get("http://h/").header("X", &value);
        assert_eq!(result.is_ok(), accepted, "{byte:#04x} gave {:?}", result.map(|r| r.to_bytes()));
    }
}

#[test]
fn content_length_is_written_for_a_body_or_a_post_or_a_put_and_for_nothing_else() {
    // RFC 9110 section 8.6: `POST` and `PUT` say their length even when the
    // body is empty; no other method without a body sends the field.
    let cases: [(&str, &str, Option<usize>); 11] = [
        ("GET", "", None),
        ("GET", "x", Some(1)),
        ("HEAD", "", None),
        ("HEAD", "abc", Some(3)),
        ("DELETE", "", None),
        ("PATCH", "", None),
        ("POST", "", Some(0)),
        ("POST", "X", Some(1)),
        ("PUT", "", Some(0)),
        ("PUT", "abc", Some(3)),
        // A method is case sensitive: `post` is a method of its own.
        ("post", "", None),
    ];
    for (method, body, length) in cases {
        let request = Request::new(method, "http://h/").unwrap().body(body.as_bytes());
        let written = text(&request);
        let field = written.split("\r\n").find(|line| line.starts_with("Content-Length: "));
        let wanted = length.map(|n| format!("Content-Length: {n}"));
        assert_eq!(field, wanted.as_deref(), "{method} with {body:?}");
        assert_eq!(request.has_body(), !body.is_empty(), "{method} with {body:?}");
    }
    // A long body counts bytes, not characters.
    let long = Request::new("POST", "http://h/").unwrap().body("é".repeat(50).as_bytes());
    assert!(text(&long).contains("Content-Length: 100\r\n"));
}

#[test]
fn expect_continue_is_written_for_a_body_and_never_without_one() {
    // RFC 9110 section 10.1.1: a request without content does not ask.
    let with_body = Request::new("POST", "http://h/p").unwrap().header("X-A", "1").unwrap().expect_continue().body(b"abc");
    assert!(with_body.expects_continue());
    assert_eq!(
        text(&with_body),
        "POST /p HTTP/1.1\r\nHost: h\r\nX-A: 1\r\nExpect: 100-continue\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc"
    );
    let no_body = Request::new("POST", "http://h/p").unwrap().expect_continue();
    assert!(!text(&no_body).contains("Expect:"));
    let not_asked = Request::new("POST", "http://h/p").unwrap().body(b"abc");
    assert!(!not_asked.expects_continue());
    assert!(!text(&not_asked).contains("Expect:"));
}

#[test]
fn a_head_is_the_request_without_its_body() {
    let request = Request::new("PUT", "http://h/p?q").unwrap().header("X-A", "1").unwrap().body(b"payload");
    let head = request.head_bytes();
    let whole = request.to_bytes();
    assert!(head.ends_with(b"\r\n\r\n"), "{:?}", String::from_utf8_lossy(&head));
    assert_eq!(&whole[..head.len()], &head[..]);
    assert_eq!(&whole[head.len()..], request.body_bytes());
    assert_eq!(&whole[head.len()..], b"payload");
    assert_eq!(request.head_bytes_to(None), head);
}

#[test]
fn the_form_the_pool_keeps_leaves_out_close_and_changes_nothing_else() {
    // RFC 9112 section 9.3: HTTP/1.1 keeps the connection unless somebody
    // says otherwise, so the pooled form says nothing.
    let request = Request::new("POST", "http://h/p").unwrap().header("X-A", "1").unwrap().body(b"abc");
    let closing = text(&request);
    let kept = String::from_utf8(request.to_bytes_keep_alive()).unwrap();
    assert_eq!(kept, closing.replace("Connection: close\r\n", ""));
    assert!(!kept.contains("Connection:"));
    let head = String::from_utf8(request.head_bytes_keep_alive()).unwrap();
    assert!(!head.contains("Connection:"));
    assert!(head.ends_with("\r\n\r\n"));
    assert_eq!(String::from_utf8(request.head_bytes()).unwrap().replace("Connection: close\r\n", ""), head);
}

#[test]
fn a_body_given_twice_is_the_last_one() {
    let request = get("http://h/").body(b"one").body(b"two");
    assert_eq!(request.body_bytes(), b"two");
    assert!(request.has_body());
    assert!(text(&request).ends_with("\r\n\r\ntwo"));
    let emptied = request.body(b"");
    assert!(emptied.body_bytes().is_empty());
    assert!(!emptied.has_body());
}

#[test]
fn a_method_that_would_split_the_request_line_is_refused() {
    // RFC 9110 section 9.1: a method is a token, and `CONNECT` is not one
    // this client sends: its target is an authority, not a path.
    for method in ["GET", "POST", "HEAD", "DELETE", "PURGE", "get", "M-SEARCH", "a1", "!#$%&'*+-.^_`|~"] {
        assert!(Request::new(method, "http://h/").is_ok(), "{method:?}");
    }
    for method in ["", "CONNECT", "connect ", " CONNECT", "GE T", "GET\tT", "GET\r", "GET\n", "GET/1.1", "GÉT", "GET HTTP/1.1"] {
        assert!(matches!(Request::new(method, "http://h/"), Err(Error::BadRequest(_))), "{method:?}");
    }
    assert_eq!(Request::new("GE T", "http://h/"), Err(Error::BadRequest("the method is not a token, or is CONNECT")));
    // Any other method is written as it is given.
    assert_eq!(Request::new("M-SEARCH", "http://h/").unwrap().method(), "M-SEARCH");
}

#[test]
fn a_field_name_that_is_not_a_token_or_that_this_client_writes_is_refused() {
    for name in ["X", "x-1", "M-SEARCH", "!#$%&'*+-.^_`|~"] {
        assert!(get("http://h/").header(name, "v").is_ok(), "{name:?}");
    }
    // `Host`, `Content-Length`, `Transfer-Encoding` and `Connection` come
    // from the client, in any letter case, and `Proxy-Authorization` comes
    // only from a `Proxy`, so it never reaches a target without one.
    for name in [
        "",
        " ",
        "X Y",
        "X:Y",
        "X\tY",
        "Host",
        "HOST",
        "host",
        "Content-Length",
        "content-length",
        "Transfer-Encoding",
        "connection",
        "Proxy-Authorization",
        "proxy-authorization",
    ] {
        assert!(matches!(get("http://h/").header(name, "v"), Err(Error::BadRequest(_))), "{name:?}");
    }
    assert_eq!(
        get("http://h/").header("Host", "evil"),
        Err(Error::BadRequest("a field name that is not a token, or one this client writes itself"))
    );
}

#[test]
fn through_a_proxy_the_target_is_written_whole() {
    // RFC 9112 section 3.2.2: a request through a proxy names the whole URL
    // in absolute-form, and `Host` is the target's.
    let proxy = Proxy::new("10.0.0.1:3128").unwrap();
    let request = get("http://example.com:8080/a?x");
    assert_eq!(
        String::from_utf8(request.write_to(Some(&proxy))).unwrap(),
        "GET http://example.com:8080/a?x HTTP/1.1\r\nHost: example.com:8080\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(request.head_bytes_to(Some(&proxy)), request.write_to(Some(&proxy)));
    // Without a proxy the target is the path, and no field names the proxy.
    assert!(!text(&request).contains("Proxy-"));
    assert!(!text(&request).contains("http://example.com"));
}

#[test]
fn proxy_authorization_is_written_to_the_proxy_and_only_there() {
    // RFC 9110 section 11.7: `Proxy-Authorization` is for the proxy, and it
    // goes in the head a proxy reads, before `Content-Length`.
    let proxy = Proxy::with_authorization("proxy.example:8080", Some("Basic dXNlcjpwYXNz")).unwrap();
    let request = Request::new("POST", "http://h/p").unwrap().header("X-A", "1").unwrap().body(b"abc");
    assert_eq!(
        String::from_utf8(request.write_to(Some(&proxy))).unwrap(),
        "POST http://h/p HTTP/1.1\r\nHost: h\r\nX-A: 1\r\nProxy-Authorization: Basic dXNlcjpwYXNz\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc"
    );
    // A query and a port of the target are part of the absolute-form.
    let proxy = Proxy::with_authorization("proxy.example:8080", Some("Basic eA==")).unwrap();
    assert_eq!(
        String::from_utf8(get("https://h:8443/p?q").write_to(Some(&proxy))).unwrap(),
        "GET http://h:8443/p?q HTTP/1.1\r\nHost: h:8443\r\nProxy-Authorization: Basic eA==\r\nConnection: close\r\n\r\n"
    );
    // The same request without a proxy holds no `Proxy-Authorization`.
    let bare = Request::new("POST", "http://h/p").unwrap().body(b"abc");
    assert!(!text(&bare).contains("Proxy-Authorization"));
}

#[test]
fn the_tunnel_request_names_the_host_and_always_the_port() {
    // RFC 9112 section 3.2.3: the target of `CONNECT` is the authority, and
    // its port is always written, the default one included.
    let proxy = Proxy::new("10.0.0.1:3128").unwrap();
    let plain = Request::new("GET", "https://example.com/x").unwrap();
    assert_eq!(
        String::from_utf8(connect_bytes(plain.url(), &proxy)).unwrap(),
        "CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n"
    );
    let other = Request::new("GET", "https://example.com:8443/x").unwrap();
    assert_eq!(
        String::from_utf8(connect_bytes(other.url(), &proxy)).unwrap(),
        "CONNECT example.com:8443 HTTP/1.1\r\nHost: example.com:8443\r\n\r\n"
    );
    // An IPv6 address is in brackets, as it is in a URL.
    let v6 = Request::new("GET", "https://[2001:db8::1]/x").unwrap();
    assert_eq!(
        String::from_utf8(connect_bytes(v6.url(), &proxy)).unwrap(),
        "CONNECT [2001:db8::1]:443 HTTP/1.1\r\nHost: [2001:db8::1]:443\r\n\r\n"
    );
    // With an authorization, it goes to the proxy that reads this request.
    let authorized = Proxy::with_authorization("10.0.0.1:3128", Some("Basic eDp5")).unwrap();
    assert_eq!(
        String::from_utf8(connect_bytes(plain.url(), &authorized)).unwrap(),
        "CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\nProxy-Authorization: Basic eDp5\r\n\r\n"
    );
    // Nothing else of a request is written there: nothing of a tunnel's
    // inside may be read by the proxy.
    let bytes = connect_bytes(plain.url(), &authorized);
    let written = String::from_utf8(bytes).unwrap();
    assert!(!written.contains("Content-Length"));
    assert!(!written.contains("Connection"));
    assert!(!written.contains("/x"));
}

#[test]
fn a_body_is_written_byte_for_byte_after_the_blank_line() {
    let body: Vec<u8> = vec![0, b'\r', b'\n', 0xff, b'=', b'\0', 0x80];
    let request = Request::new("POST", "http://h/p").unwrap().body(&body);
    let whole = request.to_bytes();
    assert_eq!(request.body_bytes(), &body[..]);
    assert_eq!(&whole[whole.len() - body.len()..], &body[..]);
    let head = String::from_utf8_lossy(&whole[..whole.len() - body.len()]).to_string();
    assert!(head.ends_with("\r\n\r\n"), "{head:?}");
    assert!(head.contains("Content-Length: 7\r\n"), "{head:?}");
    // The head alone has the same length whatever the body.
    assert_eq!(request.head_bytes().len(), whole.len() - body.len());
}

#[test]
fn the_url_of_a_request_is_the_one_it_was_read_from() {
    let request = Request::new("GET", "https://h:8443/p?q").unwrap();
    assert_eq!(request.url().to_string(), "https://h:8443/p?q");
    assert_eq!((request.url().host.as_str(), request.url().port, request.url().secure), ("h", 8443, true));
    assert_eq!(request.method(), "GET");
    assert!(matches!(Request::new("GET", "file:///etc/passwd"), Err(Error::BadUrl(_))));
}
