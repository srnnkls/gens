//! What the project's files hold.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::unit::UnitPath;
use crate::value::HeldValue;

/// What the project holds of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldFile {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Whether it carries an execute bit.
    pub executable: bool,
}

/// The values a file holds, of those a sync or a trace asked about.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct HeldValues(BTreeMap<UnitPath, HeldValue>);

impl HeldValues {
    /// The value the file holds at a unit, whether or not a package declares it there.
    #[must_use]
    pub fn at(&self, unit: &UnitPath) -> Option<&HeldValue> {
        self.0.get(unit)
    }
}

impl FromIterator<(UnitPath, HeldValue)> for HeldValues {
    fn from_iter<I: IntoIterator<Item = (UnitPath, HeldValue)>>(values: I) -> Self {
        Self(values.into_iter().collect())
    }
}
