//! [`RealHttpTransport`] — the reference adapter of `ADR-0011` item 6: the
//! hand-written HTTP/1.1 client over `std::net`, with TLS from
//! [`tls`](crate::infrastructure::tls).
//!
//! It composes the pieces and owns nothing but the composition: DNS, connect,
//! handshake, serialise, read, decode, redirect. The whole exchange runs under
//! a total deadline, because a peer that dribbles bytes forever trips no read
//! timeout; under it, each phase bounds how long one socket operation may wait.
//!
//! `execute` blocks. Per `ADR-0019` a consumer runs it on a `std::thread` pool
//! worker and takes the result back over `mpsc`; there is no async runtime in
//! this workspace and this trait does not introduce one.

use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use crate::application::ports::{HttpTransport, RequestPolicy};
use crate::domain::error::NetworkError;
use crate::domain::phase::ProtocolPhase;
use crate::domain::request::HttpRequest;
use crate::domain::response::HttpResponse;
use crate::domain::url::Url;
use crate::infrastructure::deadline::{Deadline, PhaseTimeouts};
use crate::infrastructure::dns;
use crate::infrastructure::http1::exchange::{
    ConnectionPersistence, asks_to_close, finish_exchange,
};
use crate::infrastructure::http1::message::{read_head, serialize_request};
use crate::infrastructure::http1::pool::{ConnectionPool, PoolKey};
use crate::infrastructure::limits::WireLimits;
use crate::infrastructure::redirect::{self, RedirectLimit};
use crate::infrastructure::socket::BoundedSocket;
use crate::infrastructure::stream::NetworkStream;
use crate::infrastructure::tls::TlsConnector;

/// The reference [`HttpTransport`]: real sockets, real TLS.
#[derive(Debug)]
pub struct RealHttpTransport {
    connector: TlsConnector,
    pool: ConnectionPool,
    timeouts: PhaseTimeouts,
    limits: WireLimits,
    redirects: RedirectLimit,
}

impl RealHttpTransport {
    /// Build a transport with the default budgets, ceilings and redirect limit.
    ///
    /// # Errors
    ///
    /// [`NetworkError::HandshakeRejected`] when the TLS client configuration
    /// cannot be built.
    pub fn new() -> Result<Self, NetworkError> {
        Ok(Self {
            connector: TlsConnector::new()?,
            pool: ConnectionPool::new(),
            timeouts: PhaseTimeouts::DEFAULT,
            limits: WireLimits::DEFAULT,
            redirects: RedirectLimit::DEFAULT,
        })
    }

    /// The same transport under different phase budgets.
    #[must_use]
    pub const fn with_timeouts(mut self, timeouts: PhaseTimeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    /// The same transport under different wire ceilings.
    #[must_use]
    pub const fn with_limits(mut self, limits: WireLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The same transport under a different redirect hop limit.
    #[must_use]
    pub const fn with_redirect_limit(mut self, redirects: RedirectLimit) -> Self {
        self.redirects = redirects;
        self
    }

    /// How many idle pooled connections are held.
    #[must_use]
    pub fn idle_connections(&self) -> usize {
        self.pool.idle_count()
    }

    /// One request, one response — redirects not followed.
    fn exchange(
        &self,
        request: &HttpRequest,
        deadline: &Deadline,
    ) -> Result<HttpResponse, NetworkError> {
        let key = PoolKey::of(request.url());
        if let Some(reader) = self.send_pooled(request, deadline, &key)? {
            return self.receive(reader, request, deadline, &key);
        }
        let mut fresh = self.connect(request.url(), deadline)?;
        fresh.socket_mut().arm(*deadline, self.timeouts.header());
        write_request(&mut fresh, request)
            .map_err(|error| deadline.failure(ProtocolPhase::Header, &error))?;
        self.receive(BufReader::new(fresh), request, deadline, &key)
    }

    /// Send over a pooled connection and wait for the first response byte.
    ///
    /// `None` means the request still has to go over a fresh connection: the
    /// method is not idempotent (RFC 9110 §9.2.2), nothing was pooled, or the
    /// pooled socket proved stale before we read a single byte.
    ///
    /// A timeout is returned instead, and takes the origin's other idle
    /// connections with it, as likely dead. One that another request returned
    /// meanwhile may be good; dropping it is accepted, and costs a new
    /// connection.
    fn send_pooled(
        &self,
        request: &HttpRequest,
        deadline: &Deadline,
        key: &PoolKey,
    ) -> Result<Option<BufReader<NetworkStream>>, NetworkError> {
        if !request.method().is_idempotent() {
            return Ok(None);
        }
        let Some(mut stream) = self.pool.checkout(key) else {
            return Ok(None);
        };
        stream.socket_mut().arm(*deadline, self.timeouts.header());
        let answered = write_request(&mut stream, request).and_then(|()| {
            let mut reader = BufReader::new(stream);
            await_first_byte(&mut reader).map(|()| reader)
        });
        match answered {
            Ok(reader) => Ok(Some(reader)),
            Err(error) if is_stale(error.kind()) => {
                tracing::debug!(
                    method = %request.method(),
                    authority = %request.url().authority().to_text(),
                    %error,
                    "pooled connection was stale, resending on a fresh one"
                );
                Ok(None)
            }
            Err(error) => {
                let failure = deadline.failure(ProtocolPhase::Header, &error);
                if matches!(failure, NetworkError::Timeout { .. }) {
                    self.pool.discard(key);
                }
                Err(failure)
            }
        }
    }

    fn receive(
        &self,
        mut reader: BufReader<NetworkStream>,
        request: &HttpRequest,
        deadline: &Deadline,
        key: &PoolKey,
    ) -> Result<HttpResponse, NetworkError> {
        let head = read_head(&mut reader, self.limits, deadline)?;
        reader
            .get_mut()
            .socket_mut()
            .arm(*deadline, self.timeouts.body());
        let (response, persistence) =
            finish_exchange(&mut reader, head, request.method(), self.limits, deadline)?;
        if !asks_to_close(request.headers()) {
            self.return_to_pool(reader, persistence, key);
        }
        Ok(response)
    }

    /// A connection is reusable only when the exchange left it open **and**
    /// nothing is left buffered: leftover bytes would become the first bytes of
    /// the next response.
    fn return_to_pool(
        &self,
        reader: BufReader<NetworkStream>,
        persistence: ConnectionPersistence,
        key: &PoolKey,
    ) {
        if persistence == ConnectionPersistence::Close || !reader.buffer().is_empty() {
            return;
        }
        self.pool.checkin(key.clone(), reader.into_inner());
    }

    fn connect(&self, url: &Url, deadline: &Deadline) -> Result<NetworkStream, NetworkError> {
        let addresses = dns::resolve(url.authority())?;
        deadline.check(ProtocolPhase::Connect)?;
        let socket = self.open_socket(&addresses, url, deadline)?;
        let socket = BoundedSocket::new(socket, *deadline, self.timeouts.handshake());
        if !url.scheme().is_secure() {
            return Ok(NetworkStream::Plain(socket));
        }
        let session = self.connector.connect(url.host(), socket, deadline)?;
        Ok(NetworkStream::Secure(Box::new(session)))
    }

    /// Try every resolved address in order — a host with a stale AAAA record
    /// still connects over IPv4 — and report the last failure if none answers.
    fn open_socket(
        &self,
        addresses: &[SocketAddr],
        url: &Url,
        deadline: &Deadline,
    ) -> Result<TcpStream, NetworkError> {
        let mut last = NetworkError::unreachable(
            url.authority().to_text(),
            "the resolver returned no usable address",
        );
        for address in addresses {
            let budget = connect_budget(self.timeouts.connect(), deadline)?;
            match TcpStream::connect_timeout(address, budget) {
                Ok(socket) => {
                    send_at_once(&socket);
                    return Ok(socket);
                }
                Err(error) => {
                    last = NetworkError::unreachable(url.authority().to_text(), error.to_string());
                }
            }
        }
        deadline.check(ProtocolPhase::Connect)?;
        Err(last)
    }
}

impl HttpTransport for RealHttpTransport {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        let deadline = Deadline::starting_now(self.timeouts.total());
        redirect::follow(request, policy, self.redirects, |hop| {
            deadline.check(ProtocolPhase::Redirect)?;
            self.exchange(hop, &deadline)
        })
    }
}

/// Turn Nagle off: it would hold the last piece of a large write until the
/// peer acknowledged the rest, one more round trip. A socket that refuses is
/// only slower, so the exchange goes on.
fn send_at_once(socket: &TcpStream) {
    if let Err(error) = socket.set_nodelay(true) {
        tracing::debug!(%error, "cannot set TCP_NODELAY");
    }
}

fn write_request(stream: &mut NetworkStream, request: &HttpRequest) -> io::Result<()> {
    let wire = serialize_request(request);
    stream.write_all(&wire)?;
    stream.flush()
}

/// Block until the peer has sent something, leaving it buffered. A clean end
/// of stream is an [`ErrorKind::UnexpectedEof`].
fn await_first_byte(reader: &mut impl BufRead) -> io::Result<()> {
    match reader.fill_buf() {
        Ok([]) => Err(ErrorKind::UnexpectedEof.into()),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::Interrupted => await_first_byte(reader),
        Err(error) => Err(error),
    }
}

/// Whether this failure says the peer had dropped the connection, as opposed
/// to being slow or wrong.
const fn is_stale(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
    )
}

/// What the next address may take: the connect budget, but never more than is
/// left of the exchange. A spent deadline ends the walk over addresses.
fn connect_budget(budget: Duration, deadline: &Deadline) -> Result<Duration, NetworkError> {
    const FLOOR: Duration = Duration::from_millis(1);
    deadline.check(ProtocolPhase::Connect)?;
    let remaining = deadline.remaining().unwrap_or(FLOOR);
    Ok(budget.min(remaining).max(FLOOR))
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::{RealHttpTransport, connect_budget, is_stale};
    use crate::application::ports::HttpTransport;
    use crate::domain::error::NetworkError;
    use crate::domain::phase::ProtocolPhase;
    use crate::domain::request::HttpRequest;
    use crate::domain::url::Url;
    use crate::infrastructure::deadline::{Deadline, PhaseTimeouts};
    use crate::infrastructure::mock::AllowAllPolicy;

    /// A server that answers one request with `parts`, pausing before each, and
    /// then holds the connection for three more seconds.
    fn answering(parts: &'static [(u64, &'static str)]) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let _ = peer.read(&mut [0; 1024]);
            for (pause, part) in parts {
                thread::sleep(Duration::from_millis(*pause));
                let _ = peer.write_all(part.as_bytes());
            }
            thread::sleep(Duration::from_secs(3));
        });
        Url::parse(&format!("http://{address}/")).unwrap()
    }

    /// Head reads wait the head budget and body reads the body budget.
    #[test]
    fn each_phase_has_its_own_idle_budget() {
        let timeouts = PhaseTimeouts::FAST.with_header(Duration::from_millis(500));
        let transport = RealHttpTransport::new().unwrap().with_timeouts(timeouts);

        let silent = answering(&[]);
        let error = transport
            .execute(&HttpRequest::get(silent), &AllowAllPolicy)
            .unwrap_err();
        assert!(
            matches!(
                error,
                NetworkError::Timeout {
                    phase: ProtocolPhase::Header,
                    ..
                }
            ),
            "{error}"
        );

        let slow_body = answering(&[
            (0, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n"),
            (1200, "ok"),
        ]);
        let answer = transport
            .execute(&HttpRequest::get(slow_body), &AllowAllPolicy)
            .unwrap();
        assert_eq!(answer.body().as_bytes(), b"ok");
    }

    #[test]
    fn a_new_socket_does_not_wait_to_send() {
        let url = answering(&[]);
        let address = url.authority().to_text().parse().unwrap();
        let deadline = Deadline::starting_now(Duration::from_secs(5));

        let socket = RealHttpTransport::new()
            .unwrap()
            .open_socket(&[address], &url, &deadline)
            .unwrap();

        assert!(socket.nodelay().unwrap());
    }

    #[test]
    fn the_next_address_gets_only_what_is_left_of_the_exchange() {
        let ten = Duration::from_secs(10);
        let left = Duration::from_secs(1);
        let budget = connect_budget(ten, &Deadline::starting_now(left)).unwrap();
        assert!(budget <= left, "{budget:?}");

        let spent = Deadline::starting_now(Duration::ZERO);
        thread::sleep(Duration::from_millis(1));
        let error = connect_budget(ten, &spent).unwrap_err();
        assert!(matches!(error, NetworkError::Timeout { .. }), "{error}");
        assert_eq!(error.phase(), ProtocolPhase::Connect);
    }

    /// A loopback server cannot send a reset on demand, so the kinds are
    /// pinned here.
    #[test]
    fn only_a_dropped_connection_is_stale() {
        for kind in [
            ErrorKind::UnexpectedEof,
            ErrorKind::ConnectionReset,
            ErrorKind::ConnectionAborted,
            ErrorKind::BrokenPipe,
        ] {
            assert!(is_stale(kind), "{kind}");
        }
        for kind in [ErrorKind::WouldBlock, ErrorKind::TimedOut, ErrorKind::Other] {
            assert!(!is_stale(kind), "{kind}");
        }
    }
}
