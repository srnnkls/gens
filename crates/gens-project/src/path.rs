//! Where a value lies in a project's `gens.ncl`.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use crate::nickel::field_name;

/// The names leading from a project's `gens.ncl` to a value, at least one, as `rust.lints`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FieldPath {
    first: String,
    rest: Vec<String>,
}

/// A text that leaves out a name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected PACKAGE or REGISTRY.PACKAGE, got `{0}`")]
pub struct MalformedPath(String);

impl FieldPath {
    /// The path of a field at the top level.
    #[must_use]
    pub fn top(name: &str) -> Self {
        Self {
            first: name.to_owned(),
            rest: Vec::new(),
        }
    }

    /// The path of a field of the value here.
    #[must_use]
    pub fn child(&self, name: &str) -> Self {
        let mut child = self.clone();
        child.rest.push(name.to_owned());
        child
    }

    /// Whether it is one name.
    #[must_use]
    pub fn is_top_level(&self) -> bool {
        self.rest.is_empty()
    }

    /// The names, outermost first.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        core::iter::once(&self.first)
            .chain(&self.rest)
            .map(String::as_str)
    }

    /// The name of the field at the top level.
    #[must_use]
    pub fn first(&self) -> &str {
        &self.first
    }

    /// The field's own name.
    #[must_use]
    pub fn last(&self) -> &str {
        self.rest.last().unwrap_or(&self.first)
    }

    /// The path as the command line takes it, no name quoted.
    #[must_use]
    pub fn dotted(&self) -> String {
        self.names().collect::<Vec<_>>().join(".")
    }

    /// The field at the top level, and the path from there, if it leads further.
    pub(crate) fn split_first(self) -> (String, Option<Self>) {
        let mut rest = self.rest.into_iter();
        let inner = rest.next().map(|first| Self {
            first,
            rest: rest.collect(),
        });
        (self.first, inner)
    }
}

impl FromStr for FieldPath {
    type Err = MalformedPath;

    fn from_str(text: &str) -> Result<Self, MalformedPath> {
        let mut names = text.split('.').map(str::to_owned);
        let first = names.next().unwrap_or_default();
        let rest: Vec<String> = names.collect();
        if first.is_empty() || rest.iter().any(String::is_empty) {
            return Err(MalformedPath(text.to_owned()));
        }
        Ok(Self { first, rest })
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.names().map(field_name).collect::<Vec<_>>().join("."))
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    #[test]
    fn a_path_is_names_between_dots() {
        let path: FieldPath = "rust.lints.my key".parse().unwrap();
        assert_eq!(path, FieldPath::top("rust").child("lints").child("my key"));
        assert_eq!(path.dotted(), "rust.lints.my key");
        assert_eq!(path.to_string(), r#"rust.lints."my key""#);
        for text in ["", ".", "rust.", ".lints", "rust..lints"] {
            assert_eq!(
                text.parse::<FieldPath>(),
                Err(MalformedPath(text.to_owned()))
            );
        }
    }
}
