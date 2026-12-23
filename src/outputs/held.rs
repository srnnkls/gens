//! What the project's files hold.

use gens_outputs::UnitPath;
use meros::{Current, Format, Value};

use super::sync::SyncError;

/// What the project holds of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeldFile {
    /// Its bytes.
    pub(crate) bytes: Vec<u8>,
    /// Whether it carries an execute bit.
    pub(crate) executable: bool,
}

/// A file's values by its bytes, none where it is absent.
#[derive(Debug, Clone, Copy)]
pub(super) struct HeldValues<'b> {
    format: Format,
    bytes: Option<&'b [u8]>,
}

impl<'b> HeldValues<'b> {
    pub(super) fn new(format: Format, bytes: Option<&'b [u8]>) -> Self {
        Self { format, bytes }
    }

    /// The value the file holds at a unit, whether or not a package declares it there.
    pub(super) fn at(&self, unit: &UnitPath) -> Result<Option<Value>, SyncError> {
        let Some(bytes) = self.bytes else {
            return Ok(None);
        };
        let schema = [(unit.keys().to_meros()?, unit.identity())]
            .into_iter()
            .collect();
        for held in meros::units(self.format, bytes, &schema)? {
            if let Current::Present(value) = held.current
                && UnitPath::try_from(&held.key)? == *unit
            {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }
}
