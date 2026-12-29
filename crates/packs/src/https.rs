//! The program's transport: HTTPS to public addresses.

use std::time::Duration;

use cadcraft_doc::arch::PackAddress;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::{Answer, NoAnswer, Transport, Trouble, is_public};

/// What the request says of who asks.
const USER_AGENT: &str = "CADCraft";
/// How long finding the host, connecting and waiting for its answer may each take.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long nothing may arrive.
const PER_READ: Duration = Duration::from_secs(60);

/// Asks over HTTPS, with the certificates of the system. It follows no redirect, uses no proxy, sends no cookie and
/// connects to public addresses only.
pub struct HttpsTransport {
    agent: ureq::Agent,
}

impl Default for HttpsTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpsTransport {
    pub fn new() -> Self {
        Self::with_lookup(DefaultResolver::default())
    }

    /// With another way to look names up, held to the same rule.
    fn with_lookup(lookup: impl Resolver) -> Self {
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            // The package is asked for as it is: its size and checksum are of the file itself.
            .accept_encoding("")
            .timeout_resolve(Some(PATIENCE))
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_per_read(Some(PER_READ))
            .build();
        HttpsTransport { agent: ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly(lookup)) }
    }
}

impl Transport for HttpsTransport {
    fn get(&self, address: &PackAddress, most: u64) -> Result<Answer, NoAnswer> {
        read(self.agent.get(address.as_str()).call(), most)
    }
}

/// The answer as the download takes it: a file in a packed form is refused, for unpacking it would be a second archive that
/// nobody measured.
fn read(answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>, most: u64) -> Result<Answer, NoAnswer> {
    let answer = answer.map_err(|e| describe(&e))?;
    let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let (status, location) = (answer.status().as_u16(), header("location"));
    let length = header("content-length").and_then(|n| n.trim().parse().ok());
    if is_packed(answer.headers()) {
        return Err("it sends the file in a packed form, which is not allowed".into());
    }
    // ureq unpacks gzip when any crate of the program asks it to, and then takes both headers away.
    if status == 200 && length.is_none() {
        return Err("it does not say how large the file is, or sends it in a packed form; neither is allowed".into());
    }
    let body = answer.into_body().into_with_config().limit(most).reader();
    Ok(Answer { status, location, length, body: Box::new(body) })
}

fn describe(e: &ureq::Error) -> NoAnswer {
    match e {
        ureq::Error::Timeout(_) => NoAnswer::trouble(Trouble::Silent, e),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => NoAnswer::trouble(Trouble::Unreached, e),
        ureq::Error::Io(e) if e.get_ref().is_some_and(|inner| inner.is::<NotPublic>()) => e.to_string().into(),
        ureq::Error::Io(e) => NoAnswer::trouble(Trouble::of_io(e), e),
        ureq::Error::Tls(_) => NoAnswer::trouble(Trouble::Insecure, e),
        other => NoAnswer::trouble(Trouble::Strange, other),
    }
}

/// The error of [`PublicOnly`].
#[derive(Debug)]
struct NotPublic;

impl std::fmt::Display for NotPublic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("its name leads to this computer or into a private network, which is not allowed; nothing was downloaded")
    }
}

impl std::error::Error for NotPublic {}

/// Looks names up and refuses one that leads, by any of its addresses, to a place that is not public. The connection is
/// made to the addresses that come out of here, so there is no second look-up to lie to.
#[derive(Debug)]
struct PublicOnly<L>(L);

impl<L: Resolver> Resolver for PublicOnly<L> {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        if found.iter().any(|a| !is_public(a.ip())) {
            return Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, NotPublic)));
        }
        Ok(found)
    }
}

/// Whether the answer says that it is packed.
fn is_packed(headers: &ureq::http::HeaderMap) -> bool {
    headers.get_all("content-encoding").iter().any(|v| !v.as_bytes().trim_ascii().is_empty())
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, TcpListener};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Says that every name is at these addresses.
    #[derive(Debug)]
    struct Says(Vec<SocketAddr>);

    impl Resolver for Says {
        fn resolve(&self, _: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
            let mut out = self.empty();
            self.0.iter().for_each(|a| out.push(*a));
            Ok(out)
        }
    }

    #[test]
    fn an_answer_in_any_packed_form_is_told_from_a_plain_one() {
        let of = |values: &[&[u8]]| {
            let mut h = ureq::http::HeaderMap::new();
            values.iter().for_each(|v| drop(h.append("Content-Encoding", ureq::http::HeaderValue::from_bytes(v).unwrap())));
            is_packed(&h)
        };
        assert!(!of(&[]) && !of(&[b" "]));
        assert!(of(&[b"gzip"]) && of(&[b"", b"br"]) && of(&[b"identity"]) && of(&[b"\xff"]));
    }

    /// Through ureq itself, with its gzip, as in the program: an address on this computer without TLS is the only difference.
    #[test]
    fn a_packed_answer_and_one_of_unknown_size_are_refused_and_reading_ends_at_the_limit() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/", server.local_addr().unwrap());
        // A gzip of a million zeros.
        let gz = {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            std::io::Write::write_all(&mut e, &vec![0; 1_000_000]).unwrap();
            e.finish().unwrap()
        };
        let plain = vec![7u8; 5000];
        let answers: Vec<(String, Vec<u8>)> = vec![
            (format!("Content-Length: {}\r\nContent-Encoding: gzip\r\n", gz.len()), gz.clone()),
            (format!("Content-Length: {}\r\ncontent-encoding: br\r\n", gz.len()), gz.clone()),
            ("Content-Encoding: gzip\r\n".into(), gz),
            (String::new(), plain.clone()),
            (format!("Content-Length: {}\r\n", plain.len()), plain.clone()),
            (format!("Content-Length: {}\r\n", plain.len()), plain),
        ];
        let served = std::thread::spawn(move || {
            for (headers, body) in answers {
                let (mut c, _) = server.accept().unwrap();
                let mut asked = [0; 4096];
                std::io::Read::read(&mut c, &mut asked).unwrap();
                std::io::Write::write_all(&mut c, format!("HTTP/1.1 200 OK\r\nConnection: close\r\n{headers}\r\n").as_bytes()).unwrap();
                let _ = std::io::Write::write_all(&mut c, &body);
            }
        });
        let config = ureq::Agent::config_builder().accept_encoding("").proxy(None).build();
        let get = |most: u64| read(ureq::Agent::new_with_config(config.clone()).get(&at).call(), most);
        for case in ["gzip", "br", "gzip of unknown size", "unknown size"] {
            let e = get(5000).err().unwrap_or_else(|| panic!("{case} was taken"));
            assert!(format!("{e:?}").contains("packed form"), "{case}: {e:?}");
        }
        let mut whole = Vec::new();
        let answer = get(5001).unwrap();
        assert_eq!(answer.length, Some(5000));
        std::io::Read::read_to_end(&mut { answer.body }, &mut whole).unwrap();
        assert_eq!(whole.len(), 5000);
        assert!(std::io::Read::read_to_end(&mut get(4999).unwrap().body, &mut Vec::new()).is_err());
        served.join().unwrap();
    }

    /// What goes wrong on the way is said in words that say what to do; the system's own go beside them. Through ureq, as in
    /// the program.
    #[test]
    fn trouble_on_the_way_is_told_apart_and_said_in_plain_words() {
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder().tls_config(tls).proxy(None).timeout_recv_response(Some(Duration::from_millis(300))).build();
        let get = |scheme: &str, at: SocketAddr| {
            let answer = read(ureq::Agent::new_with_config(config.clone()).get(format!("{scheme}://{at}/")).call(), 9);
            match answer.err().unwrap() {
                NoAnswer::Trouble(t, system) => (t, system),
                other => panic!("{other:?}"),
            }
        };
        // Answers one connection with `reply`; an empty one ends it, and none leaves it waiting.
        let server = |reply: Option<&'static str>| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = server.local_addr().unwrap();
            std::thread::spawn(move || {
                let (mut c, _) = server.accept().unwrap();
                let _ = std::io::Read::read(&mut c, &mut [0; 4096]);
                match reply {
                    Some(text) => drop(std::io::Write::write_all(&mut c, text.as_bytes())),
                    None => std::thread::sleep(Duration::from_secs(2)),
                }
            });
            at
        };
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(get("http", closed).0, Trouble::TurnedAway);
        assert_eq!(get("http", server(None)).0, Trouble::Silent);
        assert_eq!(get("http", server(Some("<html>Please sign in</html>\r\n\r\n"))).0, Trouble::Strange);
        assert_eq!(get("https", server(Some("HTTP/1.1 400 Bad Request\r\n\r\n"))).0, Trouble::Insecure);

        // As the system says that there is no network: no name is found, or no way leads there.
        let lookup = std::io::Error::other("failed to lookup address information: Temporary failure in name resolution");
        for e in [lookup, std::io::ErrorKind::NetworkUnreachable.into(), std::io::ErrorKind::HostUnreachable.into()] {
            let system = e.to_string();
            assert_eq!(describe(&ureq::Error::Io(e)), NoAnswer::Trouble(Trouble::Unreached, system));
        }
        for t in [Trouble::Unreached, Trouble::TurnedAway, Trouble::Silent, Trouble::Insecure, Trouble::Strange, Trouble::Lost] {
            let said = t.says("packs.example.com");
            assert!(said.contains("packs.example.com") && said.contains("ry again") && !said.contains("os error"), "{said}");
        }
    }

    /// A public name that leads to this computer, alone or behind a public address, is not connected to.
    #[test]
    fn a_name_that_leads_inside_is_never_connected_to() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        std::thread::spawn(move || server.incoming().for_each(|_| drop(seen.fetch_add(1, Ordering::SeqCst))));
        let address = PackAddress::parse("https://packs.example.com/a.zip").unwrap();
        for says in
            [vec![at], vec!["8.8.8.8:443".parse().unwrap(), at], vec!["[::1]:443".parse().unwrap()], vec!["169.254.169.254:443".parse().unwrap()]]
        {
            let e = HttpsTransport::with_lookup(Says(says)).get(&address, 9).err().unwrap();
            assert!(format!("{e:?}").contains("private network"), "{e:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "nobody was asked");
    }
}
