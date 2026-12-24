//! What a report, a trace or a flag names in a project's files.

use core::fmt;
use core::str::FromStr;

use crate::file::{FileError, ProjectFile};
use crate::unit::{MalformedUnit, UnitPath};

/// A unit in a project file, written `FILE#UNIT`, or the whole file, `FILE`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address {
    /// The file.
    pub file: ProjectFile,
    /// How much of it.
    pub extent: Extent,
}

/// How much of a file an address covers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Extent {
    /// The whole file.
    Whole,
    /// One unit.
    Unit(UnitPath),
}

/// Why a text is no address.
#[derive(Debug, thiserror::Error)]
pub enum MalformedAddress {
    /// The part before `#` names no project file.
    #[error(transparent)]
    File(#[from] FileError),
    /// The part after `#` names no unit.
    #[error(transparent)]
    Unit(#[from] MalformedUnit),
}

impl Address {
    /// The address of a whole file.
    #[must_use]
    pub fn whole(file: ProjectFile) -> Self {
        Self {
            file,
            extent: Extent::Whole,
        }
    }

    /// The address of a unit in a file.
    #[must_use]
    pub fn unit(file: ProjectFile, unit: impl Into<UnitPath>) -> Self {
        Self {
            file,
            extent: Extent::Unit(unit.into()),
        }
    }
}

impl FromStr for Address {
    type Err = MalformedAddress;

    fn from_str(text: &str) -> Result<Self, MalformedAddress> {
        let (file, extent) = match text.split_once('#') {
            Some((file, unit)) => (file, Extent::Unit(unit.parse()?)),
            None => (text, Extent::Whole),
        };
        Ok(Self {
            file: ProjectFile::parse(file)?,
            extent,
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.extent {
            Extent::Whole => write!(f, "{}", self.file),
            Extent::Unit(unit) => write!(f, "{}#{unit}", self.file),
        }
    }
}
