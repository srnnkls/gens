//! The values `gens init` fills in: from what the host tells, or as someone answers.

use alloc::format;
use alloc::string::String;
use core::fmt;

use crate::path::FieldPath;
use crate::term::Term;

/// A value `gens init` filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct Captured {
    /// Where `gens.ncl` sets it.
    pub path: FieldPath,
    /// The value.
    pub value: Term,
    /// Who gave it.
    pub from: Giver,
}

/// Who gave a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Giver {
    /// The host, read by the package's default as it is written.
    Default(String),
    /// The person asked.
    Answer,
}

impl fmt::Display for Captured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let from = match &self.from {
            Giver::Default(from) => from,
            Giver::Answer => "your answer",
        };
        let path = self.path.dotted();
        write!(f, "{path} = {}: set in gens.ncl from {from}", self.value)
    }
}

/// How the project sets the value at a path itself.
#[must_use]
pub fn settable(path: &FieldPath) -> String {
    format!(
        "set it in gens.ncl, or with `gens init --set {}=…`",
        path.dotted()
    )
}

/// A value whose default reads the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FromHost {
    /// Where `gens.ncl` sets it.
    pub path: FieldPath,
    /// The default as it is written.
    pub default: String,
    /// Whether `gens.ncl` may leave it out.
    pub optional: bool,
}

/// What a value's default gives on this host.
#[derive(Debug, Clone, PartialEq)]
pub enum Filled {
    /// A value to set.
    Set(Captured),
    /// Nothing, and `gens.ncl` leaves the value out.
    LeftOut(LeftOut),
}

/// An optional value the host cannot fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    path: FieldPath,
    why: String,
}

impl fmt::Display for LeftOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { path, why } = self;
        let (dotted, settable) = (path.dotted(), settable(path));
        write!(f, "{dotted}: gens init leaves it out: {why}; {settable}")
    }
}

/// A value the project needs that the host cannot fill.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: gens init cannot fill it; {}\n{why}", .path.dotted(), settable(.path))]
pub struct Unfillable {
    path: FieldPath,
    why: String,
}

/// Why a default gave no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// In one line.
    pub headline: String,
    /// With the source it points into.
    pub report: String,
}

impl FromHost {
    /// What becomes of the value, given what its default evaluated to.
    ///
    /// # Errors
    /// The default failed, and the project needs the value.
    pub fn filled(self, given: Result<Term, Failure>) -> Result<Filled, Unfillable> {
        let Self {
            path,
            default,
            optional,
        } = self;
        match given {
            Ok(value) => Ok(Filled::Set(Captured {
                path,
                value,
                from: Giver::Default(default),
            })),
            Err(Failure { headline, .. }) if optional => Ok(Filled::LeftOut(LeftOut {
                path,
                why: headline,
            })),
            Err(Failure { report, .. }) => Err(Unfillable { path, why: report }),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::string::ToString as _;

    use super::*;
    use crate::fixture::text;

    fn year(optional: bool) -> FromHost {
        FromHost {
            path: "license.year".parse().unwrap(),
            default: "gens.host.date.year".to_owned(),
            optional,
        }
    }

    fn no_clock() -> Failure {
        Failure {
            headline: "no clock".to_owned(),
            report: "contract broken\n  no clock".to_owned(),
        }
    }

    #[test]
    fn a_default_fills_its_value() {
        let Ok(Filled::Set(captured)) = year(false).filled(Ok(text("2026"))) else {
            panic!("not filled");
        };
        assert_eq!(
            captured.to_string(),
            r#"license.year = "2026": set in gens.ncl from gens.host.date.year"#
        );
    }

    #[test]
    fn a_failed_default_leaves_out_only_an_optional_value() {
        let Ok(Filled::LeftOut(left)) = year(true).filled(Err(no_clock())) else {
            panic!("not left out");
        };
        assert_eq!(
            left.to_string(),
            "license.year: gens init leaves it out: no clock; set it in gens.ncl, or with \
             `gens init --set license.year=…`"
        );
        assert_eq!(
            year(false).filled(Err(no_clock())).unwrap_err().to_string(),
            "license.year: gens init cannot fill it; set it in gens.ncl, or with \
             `gens init --set license.year=…`\ncontract broken\n  no clock"
        );
    }
}
