//! What an editor shows of a project: the errors of evaluating it, and where the values in its
//! files come from.

#![forbid(
    unsafe_code,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![deny(clippy::wildcard_enum_match_arm)]

mod diagnostic;
#[cfg(test)]
mod fixture;
mod position;
mod report;
mod session;
mod written;

pub use diagnostic::{Diagnostic, Failure, Refused, Related};
pub use position::{Encoding, Place, Position, Range};
pub use report::{Finding, Label, Raised, Report, Role, Severity, SourceFile};
pub use session::{
    Answer, Answering, Drafts, Evaluating, Evaluation, Listing, Locating, LookingUp, Publishing,
    Question, Reading, Record, Session, Step, Tracing,
};
pub use written::{Key, KeyName};
