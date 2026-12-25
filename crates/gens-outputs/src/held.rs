//! What the project's files hold.

use meros::{Current, Format};

use crate::file::DataFormat;
use crate::sync::SyncError;
use crate::unit::{UnitPath, UnitSite};
use crate::value::HeldValue;

/// What the project holds of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldFile {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Whether it carries an execute bit.
    pub executable: bool,
}

/// The value a file holds where a package declares one; a table of a keyed list is given without
/// the field telling it apart, as a package declares it.
///
/// # Errors
///
/// Fails for bytes that cannot be read as the format.
pub fn held_value(
    format: DataFormat,
    bytes: &[u8],
    site: &UnitSite,
) -> Result<Option<HeldValue>, SyncError> {
    let held = HeldValues::new(format.meros(), Some(bytes)).at(&site.clone().into())?;
    Ok(match (site, held) {
        (UnitSite::Listed(listed), Some(HeldValue::Table(mut table))) => {
            table.remove(listed.key());
            Some(HeldValue::Table(table))
        }
        (UnitSite::Value(_) | UnitSite::Listed(_), held) => held,
    })
}

/// A file's values by its bytes, none where it is absent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeldValues<'b> {
    format: Format,
    bytes: Option<&'b [u8]>,
}

impl<'b> HeldValues<'b> {
    pub(crate) fn new(format: Format, bytes: Option<&'b [u8]>) -> Self {
        Self { format, bytes }
    }

    /// The value the file holds at a unit, whether or not a package declares it there.
    pub(crate) fn at(&self, unit: &UnitPath) -> Result<Option<HeldValue>, SyncError> {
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
                return Ok(Some(value.into()));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(format: DataFormat, text: &str, address: &str) -> Option<HeldValue> {
        let UnitPath::Declared(site) = address.parse().unwrap() else {
            panic!("{address}: an element of a list");
        };
        held_value(format, text.as_bytes(), &site).unwrap()
    }

    #[test]
    fn a_value_is_read_past_the_comments_around_it() {
        let text = "{\n  // mine\n  \"a\": { \"b\": [1, 2,], }, // too\n}\n";
        let list = HeldValue::List(vec![HeldValue::Integer(1), HeldValue::Integer(2)]);
        assert_eq!(at(DataFormat::Jsonc, text, "a.b"), Some(list));
        assert_eq!(at(DataFormat::Jsonc, text, "a.c"), None);
    }

    #[test]
    fn a_table_of_a_keyed_list_is_held_without_its_key() {
        let text = "[[tools]]\nid = \"a\"\nv = 1\n\n[[tools]]\nid = \"b\"\nv = 2.5\n";
        assert_eq!(
            at(DataFormat::Toml, text, "tools[id=\"b\"]"),
            Some(HeldValue::Table(
                [("v".to_owned(), HeldValue::Float(2.5))].into()
            ))
        );
        assert_eq!(at(DataFormat::Toml, text, "tools[id=\"c\"]"), None);
    }
}
