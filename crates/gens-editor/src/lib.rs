//! What an editor shows of a project: the errors of evaluating it, and where the values in its
//! files come from.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

extern crate alloc;
#[cfg(test)]
extern crate std;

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
