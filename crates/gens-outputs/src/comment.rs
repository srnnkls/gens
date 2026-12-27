//! Comments gens writes beside values.

use alloc::string::String;
use alloc::vec::Vec;

/// A comment in or beside a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// The steps from the value to the one inside it the comment belongs to, none for itself.
    pub within: Vec<Within>,
    /// Where it stands.
    pub slot: Slot,
    /// Its text, without the sign that starts a comment.
    pub text: String,
}

impl Comment {
    /// The comment as one in the value around, where `step` leads to its own.
    pub(crate) fn inside(mut self, step: Within) -> Self {
        self.within.insert(0, step);
        self
    }
}

/// A step into a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within {
    /// To the value of this name in a table.
    Key(String),
    /// To the element at this place in a list.
    Index(usize),
}

/// Where a comment stands beside its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// On the lines above it.
    Above,
    /// At the end of its first line.
    Trailing,
}
