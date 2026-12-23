//! Git commits.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use core::fmt;
use core::str::FromStr;

/// A git commit's full id, as written.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Commit(String);

/// A text that is no commit id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a commit id, 40 or 64 hex digits")]
pub struct NotACommit(String);

impl Commit {
    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The id's first seven digits.
    #[must_use]
    pub fn short(&self) -> &str {
        self.0.get(..7).unwrap_or(&self.0)
    }
}

impl FromStr for Commit {
    type Err = NotACommit;

    fn from_str(text: &str) -> Result<Self, NotACommit> {
        if matches!(text.len(), 40 | 64) && text.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(NotACommit(text.to_owned()))
        }
    }
}

impl fmt::Display for Commit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_is_a_full_hex_id() {
        let sha1 = "0123456789abcdefABCDEF0123456789abcdef01";
        assert_eq!(sha1.parse::<Commit>().unwrap().short(), "0123456");
        assert!("0".repeat(64).parse::<Commit>().is_ok());
        for text in ["", "0123456", "../../../loqui", &"g".repeat(40), "main"] {
            assert!(text.parse::<Commit>().is_err(), "{text}");
        }
    }
}
