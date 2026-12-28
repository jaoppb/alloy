//! Where the session bus listens: a `DBUS_SESSION_BUS_ADDRESS` value
//! (D-Bus specification, "Server Addresses"). Only Unix sockets are used.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The longest socket path or abstract name `sockaddr_un` holds.
const MAXIMUM_NAME_BYTES: usize = 107;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum BusAddress {
    Path(PathBuf),
    Abstract(Vec<u8>),
}

impl BusAddress {
    /// The session bus of this process: the environment's address, else the
    /// `bus` socket of the runtime directory.
    pub(super) fn of_session() -> Option<Self> {
        match std::env::var_os("DBUS_SESSION_BUS_ADDRESS") {
            Some(value) => Self::parse(value.as_bytes()),
            None => Self::in_runtime_directory(&std::env::var_os("XDG_RUNTIME_DIR")?),
        }
    }

    fn in_runtime_directory(directory: &OsStr) -> Option<Self> {
        let socket = Path::new(&directory).join("bus");
        Self::path(socket.into_os_string().into_vec())
    }

    /// The first usable Unix socket among the `;`-separated addresses.
    pub(super) fn parse(value: &[u8]) -> Option<Self> {
        value.split(|byte| *byte == b';').find_map(Self::parse_one)
    }

    fn parse_one(address: &[u8]) -> Option<Self> {
        let pairs = address.strip_prefix(b"unix:")?;
        pairs.split(|byte| *byte == b',').find_map(Self::from_pair)
    }

    fn from_pair(pair: &[u8]) -> Option<Self> {
        if let Some(value) = pair.strip_prefix(b"path=") {
            return Self::path(unescape(value)?);
        }
        let name = unescape(pair.strip_prefix(b"abstract=")?)?;
        is_bounded(&name).then_some(Self::Abstract(name))
    }

    fn path(bytes: Vec<u8>) -> Option<Self> {
        let usable = is_bounded(&bytes) && bytes.starts_with(b"/") && !bytes.contains(&0);
        usable.then(|| Self::Path(PathBuf::from(OsString::from_vec(bytes))))
    }
}

const fn is_bounded(name: &[u8]) -> bool {
    !name.is_empty() && name.len() <= MAXIMUM_NAME_BYTES
}

/// `value` with its `%xx` escapes decoded, or `None` for a broken one.
fn unescape(value: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = value.iter().copied();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let digits = [bytes.next()?, bytes.next()?];
        let digits = std::str::from_utf8(&digits).ok()?;
        decoded.push(u8::from_str_radix(digits, 16).ok()?);
    }
    Some(decoded)
}
