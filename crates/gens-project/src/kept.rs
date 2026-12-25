//! The values a project holds that `gens.ncl` keeps where a package declares others.

use alloc::vec::Vec;
use core::fmt;

use gens_outputs::Address;

use crate::path::FieldPath;
use crate::term::{Settings, Term};

/// A value a project's file holds that gens did not write.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// The unit, or the file written whole.
    pub address: Address,
    /// Where the package defines the value it declares there.
    pub at: FieldPath,
    /// What the file holds.
    pub value: Term,
}

/// A value `gens.ncl` keeps as an override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    address: Address,
    at: FieldPath,
}

impl Kept {
    /// The unit kept, or the file written whole.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: kept in gens.ncl as {}", self.address, self.at)
    }
}

/// The values `gens.ncl` can keep, and the record overriding each where its package defines it.
/// Of two that one field defines, the first is kept.
#[must_use]
pub fn keep(held: impl IntoIterator<Item = Held>) -> (Vec<Kept>, Settings) {
    let mut settings = Settings::default();
    let mut kept = Vec::new();
    for Held { address, at, value } in held {
        if settings.set(at.clone(), value).is_ok() {
            kept.push(Kept { address, at });
        }
    }
    (kept, settings)
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString as _};

    use super::*;
    use crate::fixture::text;

    #[test]
    fn one_field_keeps_the_first_of_its_values() {
        let held = |address: &str, at: &str, value: Term| Held {
            address: address.parse().unwrap(),
            at: at.parse().unwrap(),
            value,
        };
        let (kept, settings) = keep([
            held("a.toml#width", "format.width", Term::Integer(100)),
            held("b.toml#width", "format.width", Term::Integer(120)),
            held("NOTES.md", "format.my notes", text("mine\n")),
        ]);
        let kept: Vec<String> = kept.iter().map(Kept::to_string).collect();
        assert_eq!(
            kept,
            [
                "a.toml#width: kept in gens.ncl as format.width",
                r#"NOTES.md: kept in gens.ncl as format."my notes""#,
            ]
        );
        assert_eq!(
            settings.to_string(),
            "{\n  format = {\n    \"my notes\" = \"mine\\n\",\n    width = 100,\n  },\n}"
        );
    }
}
