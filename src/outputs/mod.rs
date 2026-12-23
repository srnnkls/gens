//! What a sync makes of the project's files, and what a trace tells of them, decided from what
//! they hold.

#![forbid(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![deny(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod fixture;
mod held;
mod merge;
mod sync;
mod target;
mod text;
mod trace;

pub(crate) use held::HeldFile;
pub(crate) use sync::{
    Change, Decided, Ended, Found, Settle, Stop, Sync, Writes, holds_nothing, refused,
};
pub(crate) use text::{PlannedText, TextDecision, TextStep, WholeFile};
pub(crate) use trace::{Basis, Offset, Terminal, Trace, Tracing, markdown};
