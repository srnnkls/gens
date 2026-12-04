//! The explain workflow: which output a written unit comes from, and whether the file still
//! holds what was written.

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::str::FromStr;

use meros::{Force, Outcome, TargetPlan};

use crate::Result;
use crate::declaration::Declaration;
use crate::state::{self, State};
use crate::target;
use crate::unit::{Lineage, ProjectFile, UnitPath};

/// A unit in a project file, written `FILE#UNIT`.
#[derive(Debug, Clone)]
pub(crate) struct Address {
    file: ProjectFile,
    unit: UnitPath,
}

/// Whether a file still holds the value gens wrote for a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    AsWritten,
    EditedSinceWritten,
}

/// The output a written unit comes from, and the unit's status.
#[derive(Debug)]
pub(crate) struct Explanation {
    address: Address,
    lineage: Lineage,
    status: Status,
}

/// Why a unit has no explanation.
#[derive(Debug)]
pub(crate) enum Unexplained {
    NothingWritten(ProjectFile),
    NotOwned(Address),
}

impl FromStr for Address {
    type Err = Box<dyn Error + Send + Sync>;

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        let (file, unit) = text.split_once('#').ok_or("expected FILE#UNIT")?;
        Ok(Self {
            file: ProjectFile::parse(file)?,
            unit: UnitPath::try_from(unit.to_owned())?,
        })
    }
}

pub(crate) fn explain(root: &Path, address: Address) -> Result<Explanation> {
    let mut state = state::load(root)?;
    let written = state
        .remove(&address.file)
        .ok_or_else(|| Unexplained::NothingWritten(address.file.clone()))?;
    let Some(lineage) = written.lineage(&address.unit) else {
        return Err(Unexplained::NotOwned(address).into());
    };
    // Retiring the unit in a dry plan tells mine from foreign: meros would remove only a unit
    // still holding what it wrote.
    let state = State::from_iter([(address.file.clone(), written)]);
    let plan = meros::plan(
        &meros::read(target::targets(root, &Declaration::default(), &state)?)?,
        Force::Off,
    )?;
    let as_written = plan
        .targets()
        .flat_map(TargetPlan::outcomes)
        .any(|(key, outcome)| {
            key.as_str() == address.unit.as_str() && *outcome == Outcome::Removed
        });
    let status = if as_written {
        Status::AsWritten
    } else {
        Status::EditedSinceWritten
    };
    Ok(Explanation {
        address,
        lineage,
        status,
    })
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.file, self.unit)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AsWritten => "as written",
            Self::EditedSinceWritten => "edited since written",
        })
    }
}

impl fmt::Display for Explanation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            address,
            lineage,
            status,
        } = self;
        write!(f, "{address} ← {lineage} ({status})")
    }
}

impl fmt::Display for Unexplained {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingWritten(file) => write!(f, "{file}: nothing written"),
            Self::NotOwned(address) => write!(f, "{address}: not owned"),
        }
    }
}

impl Error for Unexplained {}
