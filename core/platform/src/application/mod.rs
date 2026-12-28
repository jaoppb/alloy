//! The ports a host OS adapter implements (`ADR-0010` §1, `ADR-0022`).

mod state;

pub use state::StateStorage;

use crate::domain::font::{FontCandidates, FontDirectories, GenericFamily};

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
