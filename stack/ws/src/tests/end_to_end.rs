//! The whole connection, through the public API: the client's request and the
//! server's answer (`handshake`), then frames in and out over
//! `blocking::Socket`, which is the one place where the frames, the events and
//! a stream meet.
//!
//! Every byte that crosses the stream here is one the test decided: the two
//! ends sit in memory, so each frame that the crate writes is compared with a
//! frame written by hand (RFC 6455 section 5.2 for the header, section 5.3 for
//! the mask, section 5.7 for the RFC's own example), and each message that the
//! crate reads is compared with the payload the test put on the wire. Nothing
//! here opens a socket, starts a thread or reads a clock.

use super::*;
use crate::blocking::Socket;
use crate::close::CloseCode;
use crate::connection::{Connection, State};
use crate::decode::{Limits, Message};
use crate::deflate::VALUE;
use crate::handshake::{accept, accept_deflate, Opening};
use http::request::{parse, Parsed, Request};
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::rc::Rc;

/// The 16 bytes of the RFC's example (section 4.1), which it prints as
/// `dGhlIHNhbXBsZSBub25jZQ==`.
const NONCE: [u8; 16] = *b"the sample nonce";

/// The key of that request, as section 4.1 prints it.
const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

/// The accept value of section 4.2.2 for that key: the base64 of the SHA-1 of
/// the key and the GUID.
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// One stream between two ends, held in memory: what the client writes is what
/// the server reads, and the other way round.
struct Wire {
    /// What the client has written: the server reads it.
    from_client: Rc<RefCell<Vec<u8>>>,
    /// What the server has written: the client reads it.
    from_server: Rc<RefCell<Vec<u8>>>,
    /// The most bytes one read of the stream may return.
    chunk: usize,
}

impl Wire {
    fn new() -> Wire {
        Wire {
            from_client: Rc::new(RefCell::new(Vec::new())),
            from_server: Rc::new(RefCell::new(Vec::new())),
            chunk: usize::MAX,
        }
    }

    /// A stream that already carries these bytes from the client, as a socket
    /// hands over what was read past the handshake.
    fn carrying(bytes: &[u8]) -> Wire {
        let wire = Wire::new();
        wire.from_client.borrow_mut().extend_from_slice(bytes);
        wire
    }

    /// The same stream, handing over at most `chunk` bytes at a time.
    fn with_chunk(mut self, chunk: usize) -> Wire {
        self.chunk = chunk;
        self
    }

    /// The server's end: it reads what the client wrote, from byte `at` on.
    fn server(&self, at: usize) -> End {
        End { incoming: Rc::clone(&self.from_client), at, outgoing: Rc::clone(&self.from_server), chunk: self.chunk }
    }

    /// The client's end: it reads what the server wrote, from byte `at` on.
    fn client(&self, at: usize) -> End {
        End { incoming: Rc::clone(&self.from_server), at, outgoing: Rc::clone(&self.from_client), chunk: self.chunk }
    }

    fn written_by_client(&self) -> Vec<u8> {
        self.from_client.borrow().clone()
    }

    fn written_by_server(&self) -> Vec<u8> {
        self.from_server.borrow().clone()
    }
}

/// One end of a `Wire`: it reads the bytes the other end wrote, from `at` on,
/// and appends what it writes. A read hands over at most `chunk` bytes, and
/// none at all when the other end has written nothing: that is the end of the
/// stream, as a socket sees a peer that hung up.
struct End {
    incoming: Rc<RefCell<Vec<u8>>>,
    at: usize,
    outgoing: Rc<RefCell<Vec<u8>>>,
    chunk: usize,
}

impl Read for End {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let incoming = self.incoming.borrow();
        let available = incoming.len() - self.at;
        let n = buf.len().min(self.chunk).min(available);
        buf[..n].copy_from_slice(&incoming[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

impl Write for End {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.outgoing.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The request a head of bytes makes (RFC 9112 section 3).
fn parsed(bytes: &[u8]) -> Request {
    match parse(bytes) {
        Ok(Parsed::Done(request, used)) if used == bytes.len() => request,
        other => panic!("the request did not parse: {other:?}"),
    }
}

/// A server's socket with the RFC's limits, over `wire`, reading the bytes that
/// the handshake read (`early`) first and then the stream from byte `at`.
fn server_over(wire: &Wire, at: usize, early: Vec<u8>) -> Socket<End> {
    Socket::new(wire.server(at), Connection::server(Limits::new(1 << 20)), early)
}

/// A client's socket that masks with the RFC's key, so that every frame it
/// writes is the one section 5.7 prints.
fn client_over(wire: &Wire, at: usize, early: Vec<u8>) -> Socket<End> {
    Socket::new(wire.client(at), Connection::client(Limits::new(1 << 20), Box::new(|| KEY)), early)
}

#[test]
fn the_handshake_of_the_rfc_leads_to_a_socket_that_talks_both_ways() {
    // Section 4.1: the client's request, with every field it asks for and
    // nothing else.
    let opening = Opening::new(NONCE, &["chat"]).unwrap();
    assert_eq!(opening.key(), RFC_KEY);
    let bytes = opening.request("server.example.com", "/chat", &[("Origin", "http://example.com")]).unwrap();
    assert_eq!(
        String::from_utf8(bytes.clone()).unwrap(),
        "GET /chat HTTP/1.1\r\n\
         Host: server.example.com\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Protocol: chat\r\n\
         Origin: http://example.com\r\n\r\n"
    );
    // Section 4.2.1: what the server reads of it, and section 4.2.2: the answer.
    let handshake = accept(&parsed(&bytes), &["chat"]).unwrap();
    assert_eq!(handshake.origin(), Some("http://example.com"));
    assert_eq!(handshake.protocol(), Some("chat"));
    let answer = handshake.response();
    assert_eq!(answer.status, 101);
    let accept_field: Vec<&str> = answer
        .headers()
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-accept"))
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(accept_field, [RFC_ACCEPT]);
    let headers = answer.headers().to_vec();
    // Section 4.1, the client's checks: taken, with the subprotocol it prefers
    // that the server supports, and no extension, since none was offered.
    assert_eq!(opening.check(101, &headers), Ok(Some("chat".to_string())));
    assert!(!opening.agreed_deflate(&headers));
    // Now the frames, over two ends of one stream.
    let wire = Wire::new();
    let mut client_socket = client_over(&wire, 0, Vec::new());
    let mut server_socket = server_over(&wire, 0, Vec::new());
    let mut from_client: Vec<u8> = Vec::new();
    let mut from_server: Vec<u8> = Vec::new();
    // Section 5.7: "Hello" masked, the RFC's bytes exactly.
    client_socket.send_text("Hello").unwrap();
    from_client.extend_from_slice(&[0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]);
    assert_eq!(wire.written_by_client(), from_client);
    assert_eq!(server_socket.recv().unwrap(), Some(Message::Text("Hello".into())));
    // Section 5.2: a server's frame has no mask bit and no key, so two bytes and
    // the payload.
    server_socket.send_text("hi").unwrap();
    from_server.extend_from_slice(&[0x81, 0x02, 0x68, 0x69]);
    assert_eq!(wire.written_by_server(), from_server);
    assert_eq!(client_socket.recv().unwrap(), Some(Message::Text("hi".into())));
    // A binary message, then the empty text: each one frame, each masked with
    // the key of section 5.3, so eight and six bytes.
    client_socket.send_binary(&[0x00, 0xFF]).unwrap();
    from_client.extend(masked(BINARY, &[0x00, 0xFF], KEY));
    assert_eq!(wire.written_by_client(), from_client);
    assert_eq!(server_socket.recv().unwrap(), Some(Message::Binary(vec![0x00, 0xFF])));
    client_socket.send_text("").unwrap();
    from_client.extend(masked(TEXT, b"", KEY));
    assert_eq!(wire.written_by_client(), from_client, "an empty masked frame is a header and a key");
    assert_eq!(server_socket.recv().unwrap(), Some(Message::Text(String::new())));
    assert_eq!((client_socket.state(), server_socket.state()), (State::Open, State::Open));
}

#[test]
fn a_ping_is_answered_with_its_own_payload_before_the_next_message_is_given() {
    // Section 5.5.3: the pong carries the ping's payload.
    let wire = Wire::carrying(&[client(TEXT, b"first"), client(PING, b"are you there"), client(TEXT, b"second")].concat());
    let mut socket = server_over(&wire, 0, Vec::new());
    assert_eq!(socket.recv().unwrap(), Some(Message::Text("first".into())));
    assert_eq!(wire.written_by_server(), Vec::<u8>::new(), "the ping has not been read yet");
    // The pong goes out while the second message is waited for, so a peer that
    // waits for it never waits long.
    assert_eq!(socket.recv().unwrap(), Some(Message::Text("second".into())));
    assert_eq!(wire.written_by_server(), unmasked(PONG, b"are you there"));
}

/// The frames of one conversation from a client: a text message, a ping, a
/// binary message, the empty text, a text message in two fragments, and a close
/// that says why.
fn conversation() -> Vec<u8> {
    [
        client(TEXT, b"one"),
        client(PING, b"p"),
        client(BINARY, &[0, 1]),
        client(TEXT, b""),
        client(TEXT_MORE, b"thr"),
        client(LAST, b"ee"),
        client(CLOSE, b"\x03\xE8bye"),
    ]
    .concat()
}

/// What `conversation` gives, in order, before the close.
fn conversation_messages() -> Vec<Message> {
    vec![Message::Text("one".into()), Message::Binary(vec![0, 1]), Message::Text(String::new()), Message::Text("three".into())]
}

/// What a server answers to `conversation`: a pong for the ping (section 5.5.3)
/// and a close that echoes the code with no reason (section 5.5.1).
fn conversation_answers() -> Vec<u8> {
    [unmasked(PONG, b"p"), unmasked(CLOSE, b"\x03\xE8")].concat()
}

#[test]
fn the_same_messages_come_whatever_the_stream_hands_over() {
    let bytes = conversation();
    for chunk in [1usize, 2, 3, 4, 5, 7, 8, 13, 64, usize::MAX] {
        let wire = Wire::carrying(&bytes).with_chunk(chunk);
        let mut socket = server_over(&wire, 0, Vec::new());
        for message in conversation_messages() {
            assert_eq!(socket.recv().unwrap(), Some(message), "pieces of {chunk}");
        }
        assert_eq!(socket.recv().unwrap(), None, "pieces of {chunk}: the close");
        assert_eq!(socket.state(), State::Closed);
        assert_eq!(wire.written_by_server(), conversation_answers(), "pieces of {chunk}");
    }
}

#[test]
fn the_messages_are_the_same_wherever_the_bytes_read_with_the_handshake_end() {
    // `early` is what a server read past the `101`: the frames may begin in the
    // handshake read or arrive later, and where the split falls must not matter.
    let bytes = conversation();
    for cut in 0..=bytes.len() {
        let wire = Wire::carrying(&bytes);
        let mut socket = server_over(&wire, cut, bytes[..cut].to_vec());
        for message in conversation_messages() {
            assert_eq!(socket.recv().unwrap(), Some(message), "cut at {cut}");
        }
        assert_eq!(socket.recv().unwrap(), None, "cut at {cut}: the close");
        assert_eq!(socket.state(), State::Closed);
        assert_eq!(wire.written_by_server(), conversation_answers(), "cut at {cut}");
    }
}

#[test]
fn a_fault_names_itself_in_the_close_frame_and_ends_the_socket() {
    // Section 5.1: a client's frames are masked, so an unmasked one is a
    // protocol error, which is close code 1002 (section 7.4.1).
    let wire = Wire::carrying(&unmasked(TEXT, b"x"));
    let mut socket = server_over(&wire, 0, Vec::new());
    let error = socket.recv().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(error.to_string(), "a client frame is not masked");
    assert_eq!(socket.state(), State::Closed);
    // The body is the code and the words: 2 + 28 bytes, in one frame of 30
    // behind a header of two. Nothing of the peer's own bytes is in it, so a
    // fault cannot be echoed back to it as a payload.
    let body = [&[0x03, 0xEA][..], b"a client frame is not masked"].concat();
    assert_eq!(body.len(), 30);
    assert_eq!(wire.written_by_server(), [vec![0x88, 30], body.clone()].concat());
    assert_eq!(socket.recv().unwrap(), None, "nothing more is read");
    assert_eq!(wire.written_by_server(), [vec![0x88, 30], body].concat(), "one close frame, never two");
}

#[test]
fn the_closing_handshake_over_the_stream_ends_both_ends_with_one_frame_each() {
    // Section 5.5.1: either end may start. The client's close is on the wire
    // before the server starts its own, so neither end has to wait.
    let wire = Wire::carrying(&client(CLOSE, b"\x03\xE8bye"));
    let mut server_socket = server_over(&wire, 0, Vec::new());
    server_socket.close(CloseCode::NORMAL, "done").unwrap();
    // Its own code and reason go out, and then it reads the peer's close.
    assert_eq!(wire.written_by_server(), unmasked(CLOSE, b"\x03\xE8done"));
    assert_eq!(server_socket.state(), State::Closed);
    assert_eq!(server_socket.recv().unwrap(), None, "the handshake is complete");
    // The client's end reads that close and answers it with the code echoed and
    // no reason, once, and is closed afterwards.
    let mut client_socket = client_over(&wire, 0, Vec::new());
    assert_eq!(client_socket.recv().unwrap(), None);
    assert_eq!(client_socket.state(), State::Closed);
    assert_eq!(
        wire.written_by_client(),
        [client(CLOSE, b"\x03\xE8bye"), masked(CLOSE, b"\x03\xE8", KEY)].concat(),
        "the answer is masked with the client's key and carries no reason"
    );
    assert_eq!(client_socket.recv().unwrap(), None, "nothing more is read");
}

#[test]
fn a_send_after_the_peers_close_is_not_connected() {
    let wire = Wire::carrying(&client(CLOSE, b"\x03\xE8"));
    let mut socket = server_over(&wire, 0, Vec::new());
    assert_eq!(socket.recv().unwrap(), None);
    assert_eq!(socket.state(), State::Closed);
    // Section 5.5.1: nothing follows a close frame, so both kinds of message are
    // refused, and the refusal names the `SendError` behind it.
    let error = socket.send_text("late").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    assert_eq!(error.to_string(), "Closed");
    assert_eq!(socket.send_binary(b"late").unwrap_err().to_string(), "Closed");
    assert_eq!(wire.written_by_server(), unmasked(CLOSE, b"\x03\xE8"), "nothing of the refused frames went out");
}

#[test]
fn a_stream_that_ends_between_two_messages_gives_the_whole_one_first() {
    let wire = Wire::carrying(&client(TEXT, b"whole"));
    let mut socket = server_over(&wire, 0, Vec::new());
    // The frame is whole, so the message is given even though the stream ends
    // right after it.
    assert_eq!(socket.recv().unwrap(), Some(Message::Text("whole".into())));
    // Section 7.1.7: a peer closes the TCP connection only after a close frame;
    // an end without one is an error, not a close.
    let error = socket.recv().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(error.to_string(), "the connection ended before a close");
    assert_eq!(wire.written_by_server(), Vec::<u8>::new(), "nothing is owed for an end");
    assert_eq!(socket.state(), State::Open, "an end is not a close frame");
}

#[test]
fn a_negotiated_permessage_deflate_message_crosses_the_stream_with_rsv1() {
    // RFC 7692 section 7.1: the offer names the extension and both
    // no-context-takeover flags, and the answer this crate writes is the same.
    let opening = Opening::with_deflate(NONCE, &[]).unwrap();
    let bytes = opening.request("server.example.com", "/chat", &[]).unwrap();
    let head = String::from_utf8(bytes.clone()).unwrap();
    assert!(head.contains(&format!("Sec-WebSocket-Extensions: {VALUE}\r\n")), "{head}");
    let handshake = accept_deflate(&parsed(&bytes), &[]).unwrap();
    assert!(handshake.deflate());
    let headers = handshake.response().headers().to_vec();
    assert_eq!(opening.check(101, &headers), Ok(None));
    assert!(opening.agreed_deflate(&headers));
    // Both ends of one stream, with the extension on both.
    let wire = Wire::new();
    let mut client_socket =
        Socket::new(wire.client(0), Connection::client_deflate(Limits::new(1 << 20), Box::new(|| KEY)), Vec::new());
    let mut server_socket = Socket::new(wire.server(0), Connection::server_deflate(Limits::new(1 << 20)), Vec::new());
    let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    client_socket.send_text(text).unwrap();
    let sent = wire.written_by_client();
    // RFC 7692 section 5.1: the first frame of a compressed message has RSV1;
    // RFC 6455 section 5.2: FIN and the text opcode, so 0x81 | 0x40.
    assert_eq!(sent[0], 0xC1);
    assert_eq!(sent[1] & 0x80, 0x80, "a client frame is masked");
    assert!(sent.len() < 2 + 4 + text.len(), "{} bytes for {} bytes of message: it was compressed", sent.len(), text.len());
    assert_eq!(server_socket.recv().unwrap(), Some(Message::Text(text.to_string())));
    // The other way: a server's compressed frame has RSV1 and no mask.
    server_socket.send_text(text).unwrap();
    let reply = wire.written_by_server();
    assert_eq!(reply[0], 0xC1);
    assert_eq!(reply[1] & 0x80, 0, "a server frame is never masked");
    assert!(reply.len() < 2 + text.len(), "{} bytes for {} bytes of message", reply.len(), text.len());
    assert_eq!(client_socket.recv().unwrap(), Some(Message::Text(text.to_string())));
    // The empty message is a message too, and it crosses the same way.
    client_socket.send_text("").unwrap();
    assert_eq!(server_socket.recv().unwrap(), Some(Message::Text(String::new())));
}

#[test]
fn a_transaction_of_many_messages_keeps_its_order_and_loses_no_byte() {
    // The lengths at each edge of the header of section 5.2: nothing, one byte,
    // the last of the 7-bit length, the first of the 16-bit one, the last of
    // that, and the first of the 64-bit one.
    let lengths = [0usize, 1, 124, 125, 126, 65535, 65536];
    let wire = Wire::new();
    let mut client_socket = client_over(&wire, 0, Vec::new());
    let mut server_socket = server_over(&wire, 0, Vec::new());
    let mut from_client: Vec<u8> = Vec::new();
    let mut from_server: Vec<u8> = Vec::new();
    let mut asked: Vec<Message> = Vec::new();
    let mut answered: Vec<Message> = Vec::new();
    for len in lengths {
        let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        client_socket.send_binary(&data).unwrap();
        from_client.extend(masked(BINARY, &data, KEY));
        asked.push(Message::Binary(data));
        let answer = format!("{len}");
        server_socket.send_text(&answer).unwrap();
        from_server.extend(unmasked(TEXT, answer.as_bytes()));
        answered.push(Message::Text(answer));
    }
    // Everything the crate wrote, byte for byte, in the order it was written.
    assert_eq!(wire.written_by_client(), from_client);
    assert_eq!(wire.written_by_server(), from_server);
    // And everything each end reads of the other's, in the same order.
    for (i, message) in asked.into_iter().enumerate() {
        assert_eq!(server_socket.recv().unwrap(), Some(message), "message {i}");
    }
    for (i, message) in answered.into_iter().enumerate() {
        assert_eq!(client_socket.recv().unwrap(), Some(message), "answer {i}");
    }
    assert_eq!((client_socket.state(), server_socket.state()), (State::Open, State::Open));
}
