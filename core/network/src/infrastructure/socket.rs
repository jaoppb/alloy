//! [`BoundedSocket`] — a TCP socket whose every read and write waits no longer
//! than what is left of the exchange.
//!
//! It sits *under* TLS: one plaintext read can cost `rustls` many socket reads,
//! and each of them has to meet the deadline.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::infrastructure::deadline::Deadline;

/// A socket bounded by an exchange deadline and a per-operation idle budget.
#[derive(Debug)]
pub struct BoundedSocket {
    socket: TcpStream,
    deadline: Deadline,
    idle: Duration,
}

impl BoundedSocket {
    /// Bound `socket` by `deadline`, each operation also by `idle`.
    #[must_use]
    pub const fn new(socket: TcpStream, deadline: Deadline, idle: Duration) -> Self {
        Self {
            socket,
            deadline,
            idle,
        }
    }

    /// Serve another exchange, or another phase of this one.
    pub const fn arm(&mut self, deadline: Deadline, idle: Duration) {
        self.deadline = deadline;
        self.idle = idle;
    }

    /// How long the next operation may block, or the error saying none is left.
    ///
    /// Never zero: the operating system reads that as "block forever". The
    /// error is `TimedOut`, not `WouldBlock`, which `rustls` would retry.
    fn wait_budget(&self) -> io::Result<Duration> {
        const FLOOR: Duration = Duration::from_millis(1);
        let remaining = self
            .deadline
            .remaining()
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        Ok(self.idle.min(remaining).max(FLOOR))
    }
}

/// Go on to the operation when the socket is too far gone to take a timeout.
///
/// macOS refuses `setsockopt` with `EINVAL` once both directions are shut, as
/// after a reset (`sosetoptlock`, XNU `bsd/kern/uipc_socket.c`). Such a socket
/// cannot block, so the read or write itself says what happened, and still
/// hands over whatever is buffered. An `InvalidInput` that no system call
/// raised is `std` refusing the duration, and stays an error.
fn unless_shut_down(armed: io::Result<()>) -> io::Result<()> {
    match armed {
        Err(error)
            if error.kind() == io::ErrorKind::InvalidInput && error.raw_os_error().is_some() =>
        {
            Ok(())
        }
        other => other,
    }
}

impl Read for BoundedSocket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        unless_shut_down(self.socket.set_read_timeout(Some(self.wait_budget()?)))?;
        self.socket.read(buffer)
    }
}

impl Write for BoundedSocket {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        unless_shut_down(self.socket.set_write_timeout(Some(self.wait_budget()?)))?;
        self.socket.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::Duration;

    use super::BoundedSocket;
    use crate::infrastructure::deadline::Deadline;

    /// A connected socket whose peer stays silent, and the peer.
    fn silent_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (peer, _) = listener.accept().unwrap();
        (client, peer)
    }

    #[test]
    fn a_read_never_waits_longer_than_what_is_left_of_the_exchange() {
        let (client, _peer) = silent_pair();
        let budget = Duration::from_millis(200);
        let idle = Duration::from_secs(30);
        let mut bounded = BoundedSocket::new(client, Deadline::starting_now(budget), idle);

        assert!(bounded.read(&mut [0]).is_err());

        assert!(
            bounded.socket.read_timeout().unwrap().unwrap() <= budget + Duration::from_millis(10)
        );
    }

    /// Both directions shut with bytes still buffered: the state in which
    /// macOS refuses to set a timeout.
    #[test]
    fn a_shut_down_socket_still_hands_over_what_it_buffered() {
        let (client, mut peer) = silent_pair();
        peer.write_all(b"tail").unwrap();
        drop(peer);
        std::thread::sleep(Duration::from_millis(100));
        client.shutdown(Shutdown::Write).unwrap();
        let second = Duration::from_secs(1);
        let mut bounded = BoundedSocket::new(client, Deadline::starting_now(second), second);
        let mut buffered = Vec::new();

        bounded.read_to_end(&mut buffered).unwrap();
        let refused = bounded.write(b"late").unwrap_err();

        assert_eq!(buffered, b"tail");
        assert_ne!(refused.kind(), ErrorKind::InvalidInput, "{refused}");
    }

    #[test]
    fn a_spent_deadline_refuses_the_read_without_blocking() {
        let (client, _peer) = silent_pair();
        let spent = Deadline::starting_now(Duration::ZERO);
        std::thread::sleep(Duration::from_millis(1));
        let mut bounded = BoundedSocket::new(client, spent, Duration::from_secs(30));

        let error = bounded.read(&mut [0]).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }
}
