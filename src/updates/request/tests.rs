//! The request against a server on the loopback. No test uses the network.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use ureq::tls::Certificate;

use super::*;

/// A self-signed certificate for 127.0.0.1 and its key. They are only for these tests.
const CERTIFICATE: &[u8] = include_bytes!("test_certificate.der");
const KEY: &[u8] = include_bytes!("test_key.der");

/// Give an answer with the status line `status`, more header lines and a body.
///
/// The server closes each connection after its answer. It must say so: else the client can send
/// the request after a redirect on the connection that closes.
fn reply(status: &str, headers: &str, body: &str) -> String {
    let length = body.len();
    format!(
        "HTTP/1.1 {status}\r\n{headers}Connection: close\r\nContent-Length: {length}\r\n\r\n{body}"
    )
}

/// Read the head of a request.
fn read_head(stream: &mut impl Read) -> String {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n > 0) {
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

/// Start a server that gives one of `replies` on each connection. `{address}` in a reply is
/// its own address. Give the source for it and the heads of its requests.
fn server(replies: Vec<String>) -> (Source, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    let source = source(&address);
    let (sender, heads) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            sender.send(read_head(&mut stream)).unwrap();
            // The client can close the connection before the end of a large answer.
            let _ = stream.write_all(reply.replace("{address}", &address).as_bytes());
        }
    });
    (source, heads)
}

/// Give a source for `address` without the proxy of this computer.
fn source(address: &str) -> Source {
    Source {
        address: format!("{address}latest"),
        places: vec![address.to_owned()],
        https_only: false,
        proxy: None,
        ..Source::github()
    }
}

#[test]
fn the_request_has_no_data_of_the_user() {
    let (source, heads) = server(vec![reply("200 OK", "", "the answer")]);
    assert_eq!(source.read().as_deref(), Ok("the answer"));
    let head = heads.recv().unwrap().to_lowercase();
    let mut lines: Vec<&str> = head.trim_end().split("\r\n").collect();
    lines.sort_unstable();
    let host = source.address["http://".len()..].trim_end_matches("/latest");
    assert_eq!(
        lines,
        [
            "accept: */*",
            "get /latest http/1.1",
            &format!("host: {host}"),
            "user-agent: sounder",
        ]
    );
}

#[test]
fn the_real_source_is_github_with_checked_certificates() {
    let source = Source::github();
    assert_eq!(source.address, LATEST);
    let agent = source.agent();
    assert!(agent.config().https_only());
    assert!(!agent.config().tls_config().disable_verification());
    assert!(
        PLACES
            .iter()
            .all(|place| place.starts_with("https://") && place.ends_with('/'))
    );
}

#[test]
fn a_redirect_goes_only_to_a_known_place_and_not_in_circles() {
    let moved = |to: &str| reply("301 Moved", &format!("Location: {to}\r\n"), "");
    let (source, heads) = server(vec![
        moved("{address}repositories/1"),
        reply("200 OK", "", "x"),
    ]);
    assert_eq!(source.read().as_deref(), Ok("x"));
    assert_eq!(heads.iter().count(), 2);

    for wrong in [
        "http://127.0.0.1:1/",
        "https://github.com.example/",
        "/latest",
        "",
    ] {
        let (source, _heads) = server(vec![moved(wrong)]);
        assert!(
            source.read().unwrap_err().contains("unknown address"),
            "{wrong}"
        );
    }

    let (source, heads) = server(vec![moved("{address}latest"); MAX_REDIRECTS + 1]);
    assert!(source.read().unwrap_err().contains("from one address"));
    assert_eq!(heads.iter().count(), MAX_REDIRECTS + 1);
}

#[test]
fn an_error_of_the_server_is_told_in_plain_words() {
    for (status, text) in [
        ("403 Forbidden", "Try again later"),
        ("429 Too Many Requests", "Try again later"),
        ("404 Not Found", "no published release"),
        ("500 Oops", "error 500"),
    ] {
        let (source, _heads) = server(vec![reply(status, "", "{}")]);
        let error = source.read().unwrap_err();
        assert!(error.contains(text), "{status}: {error}");
    }
}

#[test]
fn a_large_answer_stops() {
    let body = "x".repeat(MAX_ANSWER as usize + 1);
    let (source, _heads) = server(vec![reply("200 OK", "", &body)]);
    assert!(source.read().unwrap_err().contains("too large"));
}

#[test]
fn a_server_that_does_not_answer_ends_the_check() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    let silent = Source {
        time_limit: Duration::from_millis(200),
        ..source(&address)
    };
    let start = Instant::now();
    assert!(silent.read().unwrap_err().contains("in time"));
    assert!(start.elapsed() < Duration::from_secs(5));
    // The port is closed now. Windows tries again for about 2 seconds before it tells this.
    drop(listener);
    let closed = source(&address);
    assert!(closed.read().unwrap_err().contains("No connection"));
}

#[test]
fn plain_http_is_refused() {
    let (source, heads) = server(vec![reply("200 OK", "", "x")]);
    let strict = Source {
        https_only: true,
        ..source
    };
    assert!(strict.read().is_err());
    assert!(heads.try_recv().is_err(), "no request went out");
}

/// Start a server with the test certificate that gives `body` one time.
fn tls_server(body: &'static str) -> String {
    let certificate = CertificateDer::from(CERTIFICATE);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY));
    let config = rustls::ServerConfig::builder_with_provider(crypto())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("https://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (stream, _): (TcpStream, _) = listener.accept().unwrap();
        let connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
        let mut stream = rustls::StreamOwned::new(connection, stream);
        // A client that refuses the certificate ends the connection here.
        if !read_head(&mut stream).is_empty() {
            stream
                .write_all(reply("200 OK", "", body).as_bytes())
                .unwrap();
        }
    });
    address
}

#[test]
fn https_needs_a_certificate_of_a_known_authority() {
    let address = tls_server("secret");
    let unknown = Source {
        https_only: true,
        ..source(&address)
    };
    assert!(unknown.read().unwrap_err().contains("not secure"));

    let address = tls_server("secret");
    let known = Source {
        https_only: true,
        roots: RootCerts::new_with_certs(&[Certificate::from_der(CERTIFICATE)]),
        ..source(&address)
    };
    assert_eq!(known.read().as_deref(), Ok("secret"));
}
