//! A connection to the session bus under one deadline.

use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::{Duration, Instant};

use super::address::BusAddress;
use super::wire::{Call, PREFIX_BYTES, Reply, decode_reply, message_length};

/// The longest line the authentication answer may take.
const MAXIMUM_LINE_BYTES: usize = 512;

/// The most messages read while waiting for replies: signals arrive between
/// them, and a bus that only sends those must not hold us.
const MAXIMUM_MESSAGES: usize = 32;

pub(super) struct Session {
    stream: UnixStream,
    deadline: Instant,
    last_serial: u32,
}

impl Session {
    /// Connects, authenticates as this user and says hello.
    pub(super) fn open(address: &BusAddress, deadline: Instant) -> io::Result<Self> {
        let stream = match address {
            BusAddress::Path(path) => UnixStream::connect(path)?,
            BusAddress::Abstract(name) => {
                UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)?
            }
        };
        let mut session = Self {
            stream,
            deadline,
            last_serial: 0,
        };
        session.authenticate()?;
        session.send_call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            &[],
        )?;
        Ok(session)
    }

    /// `AUTH EXTERNAL` with the user id of this process, written in hex.
    fn authenticate(&mut self) -> io::Result<()> {
        let user = std::fs::metadata("/proc/self")?.uid().to_string();
        let hex = user.bytes().fold(String::new(), |mut hex, byte| {
            // Writing to a `String` cannot fail.
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        self.write(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        if !self.line()?.starts_with(b"OK ") {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.write(b"BEGIN\r\n")
    }

    /// Sends one method call and returns its serial.
    pub(super) fn send_call(
        &mut self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        arguments: &[&str],
    ) -> io::Result<u32> {
        let call = Call {
            destination,
            path,
            interface,
            member,
            arguments,
        };
        self.last_serial = self.last_serial.saturating_add(1);
        self.write(&call.encode(self.last_serial))?;
        Ok(self.last_serial)
    }

    /// The replies to `serials`, in their order.
    pub(super) fn replies<const COUNT: usize>(
        &mut self,
        serials: [u32; COUNT],
    ) -> io::Result<[Reply; COUNT]> {
        let mut replies: [Option<Reply>; COUNT] = [const { None }; COUNT];
        for _ in 0..MAXIMUM_MESSAGES {
            let message = self.message()?;
            file(&mut replies, serials, decode_reply(&message));
            if replies.iter().all(Option::is_some) {
                break;
            }
        }
        let answered: Option<Vec<Reply>> = replies.into_iter().collect();
        answered
            .and_then(|replies| replies.try_into().ok())
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    }

    fn message(&mut self) -> io::Result<Vec<u8>> {
        let mut prefix = [0; PREFIX_BYTES];
        self.fill(&mut prefix)?;
        let length =
            message_length(&prefix).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        let mut message = prefix.to_vec();
        message.resize(length, 0);
        let rest = message.get_mut(PREFIX_BYTES..).unwrap_or_default();
        self.fill(rest)?;
        Ok(message)
    }

    /// One `\r\n`-terminated line of the authentication exchange.
    fn line(&mut self) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n") {
            if line.len() >= MAXIMUM_LINE_BYTES {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            let mut byte = [0];
            self.fill(&mut byte)?;
            line.extend_from_slice(&byte);
        }
        Ok(line)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        self.stream.write_all(bytes)
    }

    /// Fills `buffer`, giving each read only what is left of the deadline.
    fn fill(&mut self, mut buffer: &mut [u8]) -> io::Result<()> {
        while !buffer.is_empty() {
            self.stream.set_read_timeout(Some(self.remaining()?))?;
            let read = self.stream.read(buffer)?;
            if read == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            buffer = buffer.get_mut(read..).unwrap_or_default();
        }
        Ok(())
    }

    fn remaining(&self) -> io::Result<Duration> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        Ok(remaining)
    }
}

/// Puts `reply` in the slot of the serial it answers.
fn file<const COUNT: usize>(
    replies: &mut [Option<Reply>; COUNT],
    serials: [u32; COUNT],
    reply: Option<(u32, Reply)>,
) {
    let Some((serial, reply)) = reply else {
        return;
    };
    let slot = serials.iter().position(|expected| *expected == serial);
    if let Some(slot) = slot.and_then(|index| replies.get_mut(index)) {
        *slot = Some(reply);
    }
}
