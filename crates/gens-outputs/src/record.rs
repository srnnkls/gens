//! What gens records of the values it wrote into one file.

use alloc::borrow::ToOwned as _;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::str::FromStr;

use crate::comment::Comment;
use crate::hash::ValueHash;
use crate::output::Policy;
use crate::syntax::{self, Step};

/// What gens wrote last into one file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Record {
    /// The values.
    pub entries: BTreeMap<UnitKey, Entry>,
    /// The tables and lists gens created around them, which go once nothing is left in them.
    pub made: BTreeSet<UnitKey>,
    /// The comments, by the value they sit in.
    pub comments: BTreeMap<UnitKey, Vec<Comment>>,
}

/// What gens wrote last at one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The hash of the value.
    pub hash: ValueHash,
    /// Whether gens keeps the value or only seeded it.
    pub policy: Policy,
}

/// An address in the one form gens records it in, ordered by its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitKey {
    text: String,
    steps: Vec<Step>,
}

/// Text that is no address in that form.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a canonical unit key")]
pub struct NotAKey(pub(crate) String);

impl UnitKey {
    /// The key's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Whether `other` is this address or lies inside it.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        other.steps.starts_with(&self.steps)
    }
}

impl From<Vec<Step>> for UnitKey {
    fn from(steps: Vec<Step>) -> Self {
        Self {
            text: syntax::written(&steps),
            steps,
        }
    }
}

impl FromStr for UnitKey {
    type Err = NotAKey;

    fn from_str(text: &str) -> Result<Self, NotAKey> {
        syntax::steps(text)
            .map(Self::from)
            .filter(|key| key.text == text)
            .ok_or_else(|| NotAKey(text.to_owned()))
    }
}

impl PartialOrd for UnitKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for UnitKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.text.cmp(&other.text)
    }
}

impl fmt::Display for UnitKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}
