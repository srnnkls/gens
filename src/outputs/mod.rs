//! What a sync makes of the project's files, decided from what they hold.

#![forbid(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![deny(clippy::wildcard_enum_match_arm)]

mod merge;
mod text;

pub(crate) use text::{
    HeldFile, PlannedText, TextChange, TextConflict, TextDecision, TextStep, WholeFile, Wrote,
};
