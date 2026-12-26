//! A buffer that stops growing at its ceiling (contract §5.5).

/// Text collected up to `limit` bytes. Going past it empties the buffer and closes it until the
/// next [`Self::clear`]: what overflows is dropped whole, never truncated.
#[derive(Debug)]
pub struct BoundedString {
    text: String,
    limit: usize,
    overflowed: bool,
}

impl BoundedString {
    /// An empty buffer holding at most `limit` bytes.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
            overflowed: false,
        }
    }

    /// Appends one character.
    pub fn push(&mut self, character: char) {
        let mut encoded = [0; 4];
        self.push_str(character.encode_utf8(&mut encoded));
    }

    /// Appends `addition`, or gives up on the whole buffer when it does not fit.
    pub fn push_str(&mut self, addition: &str) {
        if self.overflowed {
            return;
        }
        if self.text.len().saturating_add(addition.len()) > self.limit {
            self.refuse();
            return;
        }
        self.text.push_str(addition);
    }

    /// Frees the content and takes nothing more, as after an overflow.
    pub fn refuse(&mut self) {
        self.text = String::new();
        self.overflowed = true;
    }

    /// Empties the buffer and opens it again.
    pub fn clear(&mut self) {
        self.text.clear();
        self.overflowed = false;
    }

    /// The content, leaving the buffer empty and open.
    pub fn take(&mut self) -> String {
        self.overflowed = false;
        core::mem::take(&mut self.text)
    }

    /// Whether something was refused since the last [`Self::clear`].
    #[must_use]
    pub const fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Whether nothing was ever pushed: an overflowed buffer is not unused.
    #[must_use]
    pub const fn is_unused(&self) -> bool {
        self.text.is_empty() && !self.overflowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_inclusive_and_counted_in_bytes() {
        let mut buffer = BoundedString::new(3);
        buffer.push('a');
        buffer.push('é');
        assert!(!buffer.overflowed());
        assert_eq!(buffer.take(), "aé");
    }

    #[test]
    fn overflowing_keeps_nothing_and_stops_growing() {
        let mut buffer = BoundedString::new(2);
        buffer.push_str("ab");
        buffer.push('c');
        buffer.push('d');
        assert!(buffer.overflowed());
        assert!(!buffer.is_unused());
        assert_eq!(buffer.text.capacity(), 0);
        buffer.clear();
        buffer.push('e');
        assert_eq!(buffer.take(), "e");
    }
}
