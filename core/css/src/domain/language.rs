//! [`Language`] — the language of a node's content, for the casing rules that
//! depend on it (CSS Text L3 §2.1).

/// A primary language subtag (`tr`, `el`, …), in lower case. Regions and
/// scripts after it play no part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Language {
    /// The subtag, padded with zeroes: BCP 47 caps it at eight letters.
    primary: [u8; 8],
}

impl Language {
    /// The language a `lang` attribute names, or `None` for an empty value or
    /// one with no primary subtag: an unknown language.
    #[must_use]
    pub fn from_attribute(value: &str) -> Option<Self> {
        let subtag = value.split(['-', '_']).next()?.trim();
        let is_subtag = (1..=8).contains(&subtag.len())
            && subtag.bytes().all(|byte| byte.is_ascii_alphabetic());
        if !is_subtag {
            return None;
        }
        let mut primary = [0; 8];
        for (slot, byte) in primary.iter_mut().zip(subtag.bytes()) {
            *slot = byte.to_ascii_lowercase();
        }
        Some(Self { primary })
    }

    /// Whether the primary subtag is `subtag`, written in lower case.
    #[must_use]
    pub fn is(self, subtag: &str) -> bool {
        let length = self.primary.iter().position(|&byte| byte == 0);
        self.primary.get(..length.unwrap_or(self.primary.len())) == Some(subtag.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_primary_subtag_counts_in_any_case() {
        let turkish = Language::from_attribute("TR-Latn-TR").map(|language| language.is("tr"));
        assert_eq!(turkish, Some(true));
        for unknown in ["", "-x", "123", "abcdefghi"] {
            assert_eq!(Language::from_attribute(unknown), None, "{unknown}");
        }
    }
}
