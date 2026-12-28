//! The D-Bus wire format, as far as a method call with string arguments and a
//! variant answer needs it (D-Bus specification, "Message Protocol").

/// The largest message accepted. A font name fits in a fraction of it.
pub(super) const MAXIMUM_MESSAGE_BYTES: usize = 64 * 1024;

/// The bytes of a message that say how long it is.
pub(super) const PREFIX_BYTES: usize = 16;

/// How deep a variant may hold another: `Read` wraps its answer twice.
const MAXIMUM_VARIANT_DEPTH: u8 = 4;

const METHOD_CALL: u8 = 1;
const METHOD_RETURN: u8 = 2;
const ERROR: u8 = 3;

const PATH: u8 = 1;
const INTERFACE: u8 = 2;
const MEMBER: u8 = 3;
const ERROR_NAME: u8 = 4;
const REPLY_SERIAL: u8 = 5;
const DESTINATION: u8 = 6;
const SIGNATURE: u8 = 8;

/// A value carried by a reply.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Text(String),
    Number(f64),
    /// Any other type, or no value.
    Other,
}

/// What a call came back with.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Reply {
    Value(Value),
    Error(String),
}

impl Reply {
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Self::Value(Value::Text(text)) => Some(text),
            _ => None,
        }
    }
}

/// A method call of `member`, all of whose arguments are strings.
pub(super) struct Call<'call> {
    pub(super) destination: &'call str,
    pub(super) path: &'call str,
    pub(super) interface: &'call str,
    pub(super) member: &'call str,
    pub(super) arguments: &'call [&'call str],
}

impl Call<'_> {
    /// The message, numbered `serial`, in little-endian order.
    pub(super) fn encode(&self, serial: u32) -> Vec<u8> {
        let mut body = Writer::default();
        for argument in self.arguments {
            body.string(argument);
        }
        let mut message = Writer::default();
        message.bytes(&[b'l', METHOD_CALL, 0, 1]);
        message.number(length_of(&body.0));
        message.number(serial);
        let fields = self.header_fields();
        message.number(length_of(&fields));
        message.bytes(&fields);
        message.align(8);
        message.bytes(&body.0);
        message.0
    }

    fn header_fields(&self) -> Vec<u8> {
        let mut fields = Writer::default();
        fields.text_field(PATH, b'o', self.path);
        fields.text_field(DESTINATION, b's', self.destination);
        fields.text_field(INTERFACE, b's', self.interface);
        fields.text_field(MEMBER, b's', self.member);
        if !self.arguments.is_empty() {
            fields.align(8);
            fields.bytes(&[SIGNATURE, 1, b'g', 0]);
            fields.signature(&"s".repeat(self.arguments.len()));
        }
        fields.0
    }
}

fn length_of(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX)
}

/// Bytes being written. Alignment is relative to the start, which is also the
/// start of an aligned block of the message wherever one of these is used.
#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn bytes(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    fn align(&mut self, boundary: usize) {
        self.0.resize(self.0.len().next_multiple_of(boundary), 0);
    }

    fn number(&mut self, number: u32) {
        self.align(4);
        self.bytes(&number.to_le_bytes());
    }

    fn string(&mut self, text: &str) {
        self.number(length_of(text.as_bytes()));
        self.bytes(text.as_bytes());
        self.bytes(&[0]);
    }

    fn signature(&mut self, signature: &str) {
        self.bytes(&[u8::try_from(signature.len()).unwrap_or(u8::MAX)]);
        self.bytes(signature.as_bytes());
        self.bytes(&[0]);
    }

    fn text_field(&mut self, code: u8, kind: u8, text: &str) {
        self.align(8);
        self.bytes(&[code, 1, kind, 0]);
        self.string(text);
    }
}

/// How long the message starting with `prefix` is, or `None` when it is not one
/// or is longer than [`MAXIMUM_MESSAGE_BYTES`].
pub(super) fn message_length(prefix: &[u8; PREFIX_BYTES]) -> Option<usize> {
    let mut reader = Reader::of_message(prefix)?;
    reader.take(4)?;
    let body = usize::try_from(reader.number()?).ok()?;
    reader.take(4)?;
    let fields = usize::try_from(reader.number()?).ok()?;
    let length = PREFIX_BYTES
        .checked_add(fields)?
        .checked_next_multiple_of(8)?
        .checked_add(body)?;
    (length <= MAXIMUM_MESSAGE_BYTES).then_some(length)
}

/// The serial a reply or error answers and what it says; `None` for any other
/// message and for a malformed one.
pub(super) fn decode_reply(message: &[u8]) -> Option<(u32, Reply)> {
    let mut reader = Reader::of_message(message)?;
    let kind = *reader.take(4)?.get(1)?;
    let body_length = usize::try_from(reader.number()?).ok()?;
    reader.number()?;
    let header = reader.header()?;
    let serial = header.reply_serial?;
    reader.align(8)?;
    let body = Reader {
        bytes: reader.take(body_length)?,
        position: 0,
        order: reader.order,
    };
    match kind {
        METHOD_RETURN => Some((serial, Reply::Value(body.value_of(&header.signature)))),
        ERROR => Some((serial, Reply::Error(header.error_name))),
        _ => None,
    }
}

#[derive(Default)]
struct Header {
    reply_serial: Option<u32>,
    error_name: String,
    signature: String,
}

#[derive(Clone, Copy)]
enum ByteOrder {
    Little,
    Big,
}

/// Bytes being read; every step answers `None` past the end.
struct Reader<'message> {
    bytes: &'message [u8],
    position: usize,
    order: ByteOrder,
}

impl<'message> Reader<'message> {
    fn of_message(bytes: &'message [u8]) -> Option<Self> {
        let order = match bytes.first()? {
            b'l' => ByteOrder::Little,
            b'B' => ByteOrder::Big,
            _ => return None,
        };
        Some(Self {
            bytes,
            position: 0,
            order,
        })
    }

    fn take(&mut self, count: usize) -> Option<&'message [u8]> {
        let end = self.position.checked_add(count)?;
        let taken = self.bytes.get(self.position..end)?;
        self.position = end;
        Some(taken)
    }

    fn align(&mut self, boundary: usize) -> Option<()> {
        self.position = self.position.checked_next_multiple_of(boundary)?;
        Some(())
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn number(&mut self) -> Option<u32> {
        self.align(4)?;
        let bytes = self.take(4)?.try_into().ok()?;
        Some(match self.order {
            ByteOrder::Little => u32::from_le_bytes(bytes),
            ByteOrder::Big => u32::from_be_bytes(bytes),
        })
    }

    fn double(&mut self) -> Option<f64> {
        self.align(8)?;
        let bytes = self.take(8)?.try_into().ok()?;
        Some(match self.order {
            ByteOrder::Little => f64::from_le_bytes(bytes),
            ByteOrder::Big => f64::from_be_bytes(bytes),
        })
    }

    /// `length` bytes of UTF-8 and the NUL after them.
    fn text(&mut self, length: usize) -> Option<String> {
        let text = std::str::from_utf8(self.take(length)?).ok()?.to_owned();
        self.take(1)?;
        Some(text)
    }

    fn string(&mut self) -> Option<String> {
        let length = usize::try_from(self.number()?).ok()?;
        self.text(length)
    }

    fn signature(&mut self) -> Option<String> {
        let length = usize::from(self.byte()?);
        self.text(length)
    }

    /// The header fields array, which starts at the current position.
    fn header(&mut self) -> Option<Header> {
        let length = usize::try_from(self.number()?).ok()?;
        let end = self.position.checked_add(length)?;
        let mut header = Header::default();
        while self.position < end {
            self.header_field(&mut header)?;
        }
        Some(header)
    }

    fn header_field(&mut self, header: &mut Header) -> Option<()> {
        self.align(8)?;
        let code = self.byte()?;
        match self.signature()?.as_str() {
            "u" if code == REPLY_SERIAL => header.reply_serial = Some(self.number()?),
            "u" => _ = self.number()?,
            "g" if code == SIGNATURE => header.signature = self.signature()?,
            "g" => _ = self.signature()?,
            "s" if code == ERROR_NAME => header.error_name = self.string()?,
            "s" | "o" => _ = self.string()?,
            _ => return None,
        }
        Some(())
    }

    /// The value of a body whose signature is `signature`.
    fn value_of(mut self, signature: &str) -> Value {
        if signature != "v" {
            return Value::Other;
        }
        self.variant(MAXIMUM_VARIANT_DEPTH).unwrap_or(Value::Other)
    }

    fn variant(&mut self, depth: u8) -> Option<Value> {
        let inner = depth.checked_sub(1)?;
        match self.signature()?.as_str() {
            "v" => self.variant(inner),
            "s" => self.string().map(Value::Text),
            "d" => self.double().map(Value::Number),
            _ => Some(Value::Other),
        }
    }
}
