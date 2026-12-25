//! A value `gens init --set` gives.

use crate::path::{FieldPath, MalformedPath};
use alloc::borrow::ToOwned as _;
use alloc::string::String;

/// A value `--set` gives, and where `gens.ncl` sets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// Where it goes.
    pub path: FieldPath,
    /// The value.
    pub given: Given,
}

/// What `--set` gives as a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    /// A Nickel expression, given as `PATH:=TERM`.
    Expression(String),
    /// A string, given as `PATH=VALUE`.
    Text(String),
    /// The string an environment variable holds, given as `PATH=@env:NAME`.
    Variable(String),
}

impl Setting {
    /// The setting of what stands before and after the `=`.
    ///
    /// # Errors
    /// What stands before is no path.
    pub fn new(path: &str, value: String) -> Result<Self, MalformedPath> {
        if let Some(path) = path.strip_suffix(':') {
            return Ok(Self {
                path: path.parse()?,
                given: Given::Expression(value),
            });
        }
        Ok(Self {
            path: path.parse()?,
            given: match value.strip_prefix("@env:") {
                Some(name) => Given::Variable(name.to_owned()),
                None => Given::Text(value),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_an_expression_a_string_or_a_variables() {
        let given = |path: &str, value: &str| {
            let setting = Setting::new(path, value.to_owned())?;
            assert_eq!(setting.path.dotted(), "a.b c");
            Ok::<_, MalformedPath>(setting.given)
        };
        let owned = str::to_owned;
        assert_eq!(
            given("a.b c:", "@env:X"),
            Ok(Given::Expression(owned("@env:X")))
        );
        assert_eq!(given("a.b c", ":= 1"), Ok(Given::Text(owned(":= 1"))));
        assert_eq!(given("a.b c", "@env:X"), Ok(Given::Variable(owned("X"))));
        assert!(given("a.", "1").is_err());
        assert!(given(":", "1").is_err());
    }
}
