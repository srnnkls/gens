//! The oldest gens a project or a registry works with.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use semver::Version;

/// The oldest gens a `gens.ncl` works with: a version whose missing parts are 0, as `0.2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinVersion {
    text: String,
    version: Version,
}

/// A text that names no version.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`gens = \"{0}\"` is not a version, as in \"0.3.0\"")]
pub struct NotAVersion(String);

/// The oldest gens a manifest asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Oldest {
    /// None.
    #[default]
    Any,
    /// A version.
    Version(MinVersion),
    /// A text that names none.
    Unreadable(NotAVersion),
}

/// Why the running gens cannot use what a manifest describes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    /// The manifest names no version.
    #[error(transparent)]
    Unreadable(NotAVersion),
    /// The gens is older than the one needed.
    #[error(transparent)]
    Older(NeedsNewer),
}

/// A gens older than the one needed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "needs gens >= {needed}, and this is gens {running}; install it, e.g. mise use -g github:srnnkls/gens@{needed}"
)]
pub struct NeedsNewer {
    needed: String,
    running: Version,
}

impl FromStr for MinVersion {
    type Err = NotAVersion;

    fn from_str(text: &str) -> Result<Self, NotAVersion> {
        let text = text.trim();
        [text, &format!("{text}.0"), &format!("{text}.0.0")]
            .into_iter()
            .find_map(|version| Version::parse(version).ok())
            .map(|version| Self {
                text: text.to_owned(),
                version,
            })
            .ok_or_else(|| NotAVersion(text.to_owned()))
    }
}

impl Oldest {
    /// Reads the version a manifest names.
    #[must_use]
    pub fn read(text: &str) -> Self {
        match text.parse() {
            Ok(version) => Self::Version(version),
            Err(why) => Self::Unreadable(why),
        }
    }

    /// The version named, once the running gens is no older.
    ///
    /// # Errors
    /// The running gens is older, or the text names no version.
    pub fn admit(self, running: &Version) -> Result<Option<MinVersion>, Unfit> {
        match self {
            Self::Any => Ok(None),
            Self::Version(needed) => match needed.admit(running) {
                Ok(()) => Ok(Some(needed)),
                Err(why) => Err(Unfit::Older(why)),
            },
            Self::Unreadable(why) => Err(Unfit::Unreadable(why)),
        }
    }
}

impl MinVersion {
    /// Refuses a running gens older than this one.
    fn admit(&self, running: &Version) -> Result<(), NeedsNewer> {
        if *running < self.version {
            return Err(NeedsNewer {
                needed: self.text.clone(),
                running: running.clone(),
            });
        }
        Ok(())
    }

    /// The newest of several minimums, the last one named among equals.
    pub(crate) fn newest<'a>(minimums: impl IntoIterator<Item = &'a Self>) -> Option<&'a Self> {
        minimums
            .into_iter()
            .max_by(|left, right| left.version.cmp(&right.version))
    }

    /// The version as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for MinVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    fn admitted(needed: &str, running: &str) -> bool {
        let needed: MinVersion = needed.parse().unwrap();
        needed.admit(&running.parse().unwrap()).is_ok()
    }

    #[test]
    fn a_gens_as_new_as_the_minimum_is_admitted() {
        for needed in ["0.4.3", "0.4", " 0 ", "0.4.3-rc.1"] {
            assert!(admitted(needed, "0.4.3"), "{needed}");
        }
        assert!(!admitted("0.4.4", "0.4.3"));
        assert!(!admitted("0.4.3", "0.4.3-rc.1"));
    }

    #[test]
    fn an_older_gens_is_told_which_to_install() {
        let needed: MinVersion = " 99.0 ".parse().unwrap();
        assert_eq!(
            needed
                .admit(&Version::new(0, 4, 3))
                .unwrap_err()
                .to_string(),
            "needs gens >= 99.0, and this is gens 0.4.3; install it, \
             e.g. mise use -g github:srnnkls/gens@99.0"
        );
    }

    #[test]
    fn a_range_is_no_minimum() {
        for text in [">=0.1", "0.1, <0.2", "newest", "0.1.0.0", ""] {
            assert!(text.parse::<MinVersion>().is_err(), "{text}");
        }
    }

    #[test]
    fn the_newest_minimum_compares_as_a_version() {
        let minimums = ["0.2", "0.10.0", "0.9.1"].map(|text| text.parse().unwrap());
        assert_eq!(MinVersion::newest(&minimums).unwrap().as_str(), "0.10.0");
        assert_eq!(MinVersion::newest([]), None);
    }
}
