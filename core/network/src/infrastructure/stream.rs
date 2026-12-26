//! [`NetworkStream`] — a cleartext or TLS connection, behind one `Read + Write`
//! face.
//!
//! The HTTP/1.1 layer above never branches on which it has: that is the whole
//! reason [`tls`](crate::infrastructure::tls) can be the only production module
//! in the workspace that names `rustls`.

use std::io::{Read, Write};

use crate::infrastructure::socket::BoundedSocket;
use crate::infrastructure::tls::TlsStream;

/// A connection to a peer.
#[derive(Debug)]
pub enum NetworkStream {
    /// Cleartext over TCP.
    Plain(BoundedSocket),
    /// TLS over TCP. Boxed because the TLS session carries record buffers and
    /// would otherwise make every `NetworkStream` that size.
    Secure(Box<TlsStream>),
}

impl NetworkStream {
    /// The socket underneath, whichever variant this is.
    pub const fn socket_mut(&mut self) -> &mut BoundedSocket {
        match self {
            Self::Plain(socket) => socket,
            Self::Secure(session) => session.socket_mut(),
        }
    }
}

impl Read for NetworkStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buffer),
            Self::Secure(session) => session.read(buffer),
        }
    }
}

impl Write for NetworkStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.write(buffer),
            Self::Secure(session) => session.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(socket) => socket.flush(),
            Self::Secure(session) => session.flush(),
        }
    }
}
