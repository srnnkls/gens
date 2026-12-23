//! What packages write into a project's files: values and whole files, and where each comes from.

#![forbid(
    unsafe_code,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![deny(clippy::wildcard_enum_match_arm)]

mod address;
mod declaration;
mod file;
mod origin;
mod output;
mod places;
mod state;
mod unit;

pub use address::{Address, Extent, MalformedAddress};
pub use declaration::{
    Claim, ClaimedFile, ClaimedText, ClaimedValues, Claims, Declaration, Overlap,
};
pub use file::{DataFormat, FileError, NoFormat, ProjectFile};
pub use origin::{Lineage, MalformedOrigin, Origin, PackageName, Provenance, Reach, Source};
pub use output::{
    Definition, Holds, Output, OutputFile, OutputUnit, OutputValues, Proposal, Provider, Refusal,
    Setting, Text,
};
pub use places::Places;
pub use state::{
    Acquired, Kept, NotAHash, State, TextHash, Written, WrittenText, WrittenUnit, WrittenValues,
};
pub use unit::{Container, Keys, Listed, MalformedUnit, Misnamed, UnitPath, UnitSite};
