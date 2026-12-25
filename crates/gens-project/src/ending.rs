//! How a change of `gens.ncl` ends when the sync after it fails.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
/// What a failed sync recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// Nothing that needs the changed `gens.ncl`.
    Nothing,
    /// Values of gens's that only the `gens.ncl` it read declares.
    Values,
}

/// What becomes of `gens.ncl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// It goes back to what it held, and `gens.lock` with it.
    PutBack,
    /// It keeps its change, and `gens.lock` the pins the sync read.
    Kept,
    /// It holds what it held before.
    Unchanged,
}

impl Ending {
    /// The end of a change from the text `before` to the text `now`, none for no file.
    #[must_use]
    pub fn of(recorded: Recorded, before: Option<&str>, now: Option<&str>) -> Self {
        match recorded {
            Recorded::Nothing => Self::PutBack,
            Recorded::Values if now == before => Self::Unchanged,
            Recorded::Values => Self::Kept,
        }
    }

    /// What to say of it, where `finish` is the command that syncs the change.
    #[must_use]
    pub fn note(self, finish: &str) -> String {
        match self {
            Self::PutBack | Self::Unchanged => "gens.ncl is left as it was".to_owned(),
            Self::Kept => format!("gens.ncl keeps the change; `{finish}` finishes it"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_stays_only_for_the_values_recorded_from_it() {
        let ending = |recorded, now| Ending::of(recorded, Some("{}"), now);
        assert_eq!(
            ending(Recorded::Nothing, Some("{ a = 1 }")),
            Ending::PutBack
        );
        assert_eq!(ending(Recorded::Values, Some("{ a = 1 }")), Ending::Kept);
        assert_eq!(ending(Recorded::Values, Some("{}")), Ending::Unchanged);
        assert_eq!(Ending::of(Recorded::Values, None, Some("{}")), Ending::Kept);
    }
}
