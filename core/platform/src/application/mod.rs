//! The ports a host OS adapter implements (`ADR-0010` §1, `ADR-0022`).

use std::time::Instant;

use crate::domain::font::{FontCandidates, FontDirectories, GenericFamily};
use crate::domain::ui_font::UiFonts;

/// Where the host OS installs fonts.
///
/// Best-effort by contract: an answer names directories and families that
/// *may* exist. Treating a missing one as "unavailable" is the caller's job.
pub trait FontLocator {
    /// The directories to scan for installed fonts, most preferred first.
    fn font_directories(&self) -> FontDirectories;

    /// The names of families that serve as `family`, most preferred first.
    fn generic_family_candidates(&self, family: GenericFamily) -> FontCandidates;
}

/// The fonts the host OS uses in its own interface.
pub trait UiFontQuery {
    /// Asks the host. May block, and gives up at `deadline` where waiting is
    /// possible; a host that does not answer names no font.
    fn ui_fonts(&self, deadline: Instant) -> UiFonts;
}
