//! The explain workflow: which output a written unit comes from, and whether the file still
//! holds what was written.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use meros::{Entry, Force, Outcome, TargetPlan};

use crate::Result;
use crate::declaration::Declaration;
use crate::state::{self, State};
use crate::target;
use crate::text;
use crate::unit::{Lineage, ProjectFile, UnitPath};

/// A unit in a project file, written `FILE#UNIT`, or a file written whole, `FILE`.
#[derive(Debug, Clone)]
pub(crate) struct Address {
    file: ProjectFile,
    unit: Option<UnitPath>,
}

/// Whether a file still holds the value gens wrote for a unit; a seeded unit is the project's
/// once written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    AsWritten,
    EditedSinceWritten,
    Seeded,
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

impl Address {
    pub(crate) fn new(file: ProjectFile, unit: Option<UnitPath>) -> Self {
        Self { file, unit }
    }
}

impl FromStr for Address {
    type Err = Box<dyn Error + Send + Sync>;

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        let (file, unit) = match text.split_once('#') {
            Some((file, unit)) => (file, Some(UnitPath::try_from(unit.to_owned())?)),
            None => (text, None),
        };
        Ok(Self {
            file: ProjectFile::parse(file)?,
            unit,
        })
    }
}

pub(crate) fn explain(root: &Path, address: Address) -> Result<Explanation> {
    let mut state = state::load(root)?;
    let written = state
        .remove(&address.file)
        .ok_or_else(|| Unexplained::NothingWritten(address.file.clone()))?;
    let Some(unit) = &address.unit else {
        let (Some(lineage), Some(text)) = (written.text_lineage(), &written.text) else {
            return Err(Unexplained::NotOwned(address).into());
        };
        let held = fs::read(address.file.under(root)).map(|bytes| text::hash(&bytes));
        let status = if held.is_ok_and(|held| held == text.hash) {
            Status::AsWritten
        } else {
            Status::EditedSinceWritten
        };
        return Ok(Explanation {
            address,
            lineage,
            status,
        });
    };
    let Some(lineage) = written.lineage(unit) else {
        return Err(Unexplained::NotOwned(address).into());
    };
    let seeded = written.record.entries.iter().any(|(key, entry)| {
        UnitPath::recorded(key) == *unit && matches!(entry, Entry::Seeded { .. })
    });
    if seeded {
        return Ok(Explanation {
            address,
            lineage,
            status: Status::Seeded,
        });
    }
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
        .any(|(key, outcome)| key.as_str() == unit.as_str() && *outcome == Outcome::Removed);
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
        write!(f, "{}", self.file)?;
        match &self.unit {
            Some(unit) => write!(f, "#{unit}"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AsWritten => "as written",
            Self::EditedSinceWritten => "edited since written",
            Self::Seeded => "seeded, the project's since",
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
