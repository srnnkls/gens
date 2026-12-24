//! What the next sync makes of the values in one file.

use alloc::collections::BTreeMap;

use crate::file::{DataFormat, ProjectFile};
use crate::record::{Record, UnitKey};

/// The plan of one file's values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// The file.
    pub file: ProjectFile,
    /// How it is written.
    pub format: DataFormat,
    /// What becomes of each value.
    pub outcomes: BTreeMap<UnitKey, Outcome>,
    /// What is recorded of the file once the plan is carried out.
    pub record: Record,
}

/// What a plan does to one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Leaves it as it is.
    Unchanged,
    /// Writes it where the file lacks it.
    Created,
    /// Writes over what gens wrote last.
    Replaced,
    /// Removes what gens wrote last.
    Removed,
    /// Leaves it to the project.
    Released,
    /// Cannot write it.
    Conflict(Conflict),
}

/// Why a value cannot be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The value, or the recorded one that writing it would bring back.
    pub unit: UnitKey,
    /// The reason.
    pub cause: Cause,
}

/// What stands against writing a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The file holds another value there than gens wrote last or would write now.
    Another,
    /// The file lacks the value gens wrote last.
    Gone,
    /// The value holds a comment a write would lose.
    Commented,
    /// Several entries of the file share its key.
    Duplicate,
    /// The file holds something of another kind around it.
    Misplaced,
    /// The file holds a value there without a canonical form.
    Unhashable,
}
