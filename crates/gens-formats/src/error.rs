use gens_outputs::{FileError, MalformedUnit, NotAKey};

/// Why the values of a file cannot be read, planned or written.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A planned file lies outside the project.
    #[error(transparent)]
    File(#[from] FileError),
    /// A file holds a value where gens writes none.
    #[error(transparent)]
    Unit(#[from] MalformedUnit),
    /// meros takes no value at a unit's keys.
    #[error(transparent)]
    Path(#[from] meros::PathError),
    /// gens does not read an address meros writes.
    #[error(transparent)]
    Key(#[from] NotAKey),
    /// meros does not read an address gens writes.
    #[error(transparent)]
    Unkeyed(#[from] meros::UnitKeyError),
    /// A file cannot be read as its format, or its declaration is none.
    #[error(transparent)]
    Read(#[from] meros::ReadError),
    /// A file cannot be read as its format.
    #[error(transparent)]
    Format(#[from] meros::FormatError),
    /// A file cannot be edited.
    #[error(transparent)]
    Plan(#[from] meros::PlanError),
    /// A value a file holds cannot be recorded.
    #[error(transparent)]
    Adopt(#[from] meros::AdoptError),
    /// The plan was refused, with nothing written.
    #[error(transparent)]
    Refused(meros::ApplyError),
}
