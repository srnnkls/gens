//! What packages write into a project's files: values and whole files, and where each comes from.

#![forbid(
    unsafe_code,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]
#![deny(clippy::wildcard_enum_match_arm)]

mod declaration;
mod unit;

pub use declaration::{
    Claim, ClaimedFile, Declaration, Definition, FileDeclaration, OutputDeclaration, Overlap,
    Places, Proposal, Refusal, Text,
};
pub use unit::{
    Container, FileError, Keys, Lineage, Listed, MalformedOrigin, MalformedUnit, Misnamed, Origin,
    ProjectFile, Provenance, Source, UnitPath, UnitSite, short,
};
