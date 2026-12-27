//! What packages write into a project's files: values and whole files, where each comes from, what
//! a sync makes of what the files hold, and what a trace tells of it.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod address;
mod comment;
mod declaration;
mod file;
#[cfg(test)]
mod fixture;
mod hash;
mod held;
mod json;
mod merge;
mod origin;
mod output;
mod package;
mod places;
mod plan;
mod record;
mod state;
mod sync;
mod syntax;
mod taking;
mod target;
mod text;
mod trace;
mod unit;
mod value;
mod writing;

pub use address::{Address, Extent, MalformedAddress};
pub use comment::{Comment, Slot, Within};
pub use declaration::{
    Claim, ClaimedFile, ClaimedText, ClaimedValues, Claims, Declaration, Overlap,
};
pub use file::{DataFormat, FileError, NoFormat, ProjectFile};
pub use hash::{NotAHash, TextHash, ValueHash};
pub use held::{HeldFile, HeldValues};
pub use json::quoted;
pub use origin::{Lineage, MalformedOrigin, Origin, PackageName, Provenance, Reach, Source};
pub use output::{
    Definition, Holds, Output, OutputFile, OutputUnit, OutputValues, Policy, Proposal, Provider,
    Refusal, Setting, Text,
};
pub use package::{NotMerged, Package, Packages, Proposals};
pub use places::Places;
pub use plan::{Cause, Conflict, Outcome, Planned};
pub use record::{Entry, NotAKey, Record, UnitKey};
pub use state::{Acquired, Kept, State, Whence, Written, WrittenText, WrittenUnit, WrittenValues};
pub use sync::{
    Asked, Change, Found, LookingUp, Settle, Sync, SyncError, SyncStep, crowding, refused,
};
pub use taking::{Offer, TakeStep, Taken, Taking};
pub use target::{Declared, Target, Unwritable};
pub use text::{
    LostText, PlannedText, TextChange, TextConflict, TextDecision, TextStep, TextWrite, WholeFile,
    Wrote,
};
pub use trace::{
    Basis, Line, Offset, PlannedTracing, Terminal, TextTracing, Trace, TraceError, TraceStep,
    Tracing, ValuesTracing, markdown,
};
pub use unit::{
    Container, KeyedList, Keys, ListSite, Listed, ListedField, MalformedUnit, Misnamed, UnitPath,
    UnitSite,
};
pub use value::{Finite, HeldValue, Integer, Undeclarable, Unfit, Value};
pub use writing::{
    Attempt, Carried, Clearing, Ended, Stop, WriteStep, Writes, Writing, holds_nothing,
};
