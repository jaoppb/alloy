//! [`BoundedSocket`] — a TCP socket whose every read and write waits no longer
//! than what is left of the exchange.
//!
//! It sits *under* TLS: one plaintext read can cost `rustls` many socket reads,
//! and each of them has to meet the deadline.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::infrastructure::deadline::Deadline;

/// The most one write call hands the socket, so the deadline is looked at again
/// between windows: macOS restarts the send timeout each time a single large
/// write waits for room. It holds a full TLS record, so none is split.
const WRITE_WINDOW: usize = 32 * 1024;

/// Windows `ERROR_IO_PENDING`, named `WSA_IO_PENDING` by Winsock.
const IO_PENDING: i32 = 997;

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

/// How many of the leading `buffers` fit, whole, in one [`WRITE_WINDOW`].
fn fitting(buffers: &[io::IoSlice<'_>]) -> usize {
    buffers
        .iter()
        .scan(0_usize, |total, buffer| {
            *total = total.saturating_add(buffer.len());
            Some(*total)
        })
        .take_while(|total| *total <= WRITE_WINDOW)
        .count()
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

/// Name a Windows timeout that `std` leaves unnamed.
///
/// An expired `SO_RCVTIMEO` or `SO_SNDTIMEO` is documented as `WSAETIMEDOUT`,
/// which `std` already reads as `TimedOut`, but a `windows-2022` run saw
/// [`IO_PENDING`] instead. Winsock documents that code for overlapped
/// operations only, and these calls block, so here it can only be the wait
/// running out. No other system we support uses the number.
fn unless_pending(outcome: io::Result<usize>) -> io::Result<usize> {
    outcome.map_err(|error| {
        if error.raw_os_error() == Some(IO_PENDING) {
            return io::Error::new(io::ErrorKind::TimedOut, error);
        }
        error
    })
}

impl Read for BoundedSocket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        unless_shut_down(self.socket.set_read_timeout(Some(self.wait_budget()?)))?;
        unless_pending(self.socket.read(buffer))
    }
}

impl Write for BoundedSocket {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        unless_shut_down(self.socket.set_write_timeout(Some(self.wait_budget()?)))?;
        let window = buffer.get(..WRITE_WINDOW).unwrap_or(buffer);
        unless_pending(self.socket.write(window))
    }

    /// `rustls` sends its queued records in one vectored call; the default
    /// would send only the first, and Nagle would hold back the next.
    fn write_vectored(&mut self, buffers: &[io::IoSlice<'_>]) -> io::Result<usize> {
        let whole = buffers.get(..fitting(buffers)).unwrap_or_default();
        if whole.iter().all(|buffer| buffer.is_empty()) {
            let first = buffers.iter().find(|buffer| !buffer.is_empty());
            return self.write(first.map_or(&[], |buffer| &**buffer));
        }
        unless_shut_down(self.socket.set_write_timeout(Some(self.wait_budget()?)))?;
        unless_pending(self.socket.write_vectored(whole))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::{self, ErrorKind, IoSlice, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{BoundedSocket, IO_PENDING, WRITE_WINDOW, unless_pending};
    use crate::domain::error::NetworkError;
    use crate::domain::phase::ProtocolPhase;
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

    /// A bounded socket with room to spare in both budgets, and its peer.
    fn roomy_pair() -> (BoundedSocket, TcpStream) {
        let (client, peer) = silent_pair();
        let second = Duration::from_secs(1);
        let bounded = BoundedSocket::new(client, Deadline::starting_now(second), second);
        (bounded, peer)
    }

    #[test]
    fn a_vectored_write_sends_every_buffer_at_once() {
        let (mut bounded, _peer) = roomy_pair();

        let written = bounded
            .write_vectored(&[IoSlice::new(b"ab"), IoSlice::new(b"cd")])
            .unwrap();

        assert_eq!(written, 4);
    }

    #[test]
    fn one_write_call_never_takes_more_than_the_window() {
        let large = vec![0; 3 * WRITE_WINDOW];
        let most = &large[..WRITE_WINDOW / 4 * 3];
        let (mut bounded, _peer) = roomy_pair();

        assert!(bounded.write(&large).unwrap() <= WRITE_WINDOW);
        let several = bounded
            .write_vectored(&[IoSlice::new(most), IoSlice::new(most)])
            .unwrap();
        assert!(several <= most.len(), "{several}");
        let oversized = bounded
            .write_vectored(&[IoSlice::new(b""), IoSlice::new(&large)])
            .unwrap();
        assert!((1..=WRITE_WINDOW).contains(&oversized), "{oversized}");
    }

    #[test]
    fn a_write_to_a_peer_that_does_not_read_ends_at_the_deadline() {
        let (client, peer) = silent_pair();
        // Dropping the peer later keeps an unbounded write from hanging the run.
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(5));
            drop(peer);
        });
        let budget = Deadline::starting_now(Duration::from_millis(200));
        let mut bounded = BoundedSocket::new(client, budget, Duration::from_secs(5));
        let started = Instant::now();

        let refused = bounded.write_all(&vec![0; 32 * 1024 * 1024]);

        assert!(refused.is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    /// TLS sends everything this way, so this is the write timeout of every
    /// HTTPS exchange.
    #[test]
    fn a_vectored_write_to_a_peer_that_does_not_read_ends_at_the_deadline() {
        let (client, peer) = silent_pair();
        // Dropping the peer later keeps an unbounded write from hanging the run.
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(5));
            drop(peer);
        });
        let budget = Deadline::starting_now(Duration::from_millis(200));
        let mut bounded = BoundedSocket::new(client, budget, Duration::from_secs(5));
        let half = vec![0; WRITE_WINDOW / 2];
        let buffers = [IoSlice::new(&half), IoSlice::new(&half)];
        let started = Instant::now();

        while bounded.write_vectored(&buffers).is_ok() && started.elapsed() < Duration::from_secs(8)
        {
        }

        assert!(started.elapsed() < Duration::from_secs(2));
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

    /// The race that raises it cannot be forced, so the error is built here.
    #[test]
    fn a_pending_operation_is_a_timeout_of_its_phase() {
        let pending = io::Error::from_raw_os_error(IO_PENDING);
        let deadline = Deadline::starting_now(Duration::from_secs(1));

        let error = unless_pending(Err(pending)).unwrap_err();
        let failure = deadline.failure(ProtocolPhase::Handshake, &error);

        assert!(
            matches!(
                failure,
                NetworkError::Timeout {
                    phase: ProtocolPhase::Handshake,
                    ..
                }
            ),
            "{failure}"
        );
    }

    #[test]
    fn no_other_error_becomes_a_timeout() {
        // The neighbours of 997, then access denied and a Winsock reset.
        for code in [IO_PENDING - 1, IO_PENDING + 1, 5, 10054] {
            let error = unless_pending(Err(io::Error::from_raw_os_error(code))).unwrap_err();

            assert_eq!(error.raw_os_error(), Some(code));
        }
        let unraised = unless_pending(Err(ErrorKind::UnexpectedEof.into())).unwrap_err();

        assert_eq!(unraised.kind(), ErrorKind::UnexpectedEof);
    }
}
