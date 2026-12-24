//! Reads a project's `gens.ncl` and its registries with Nickel: what they declare, what their
//! packages write, and which values they leave to the project. Reads and prints `gens.lock` and
//! `.gens/state.ncl`.

#![forbid(unsafe_code)]
#![expect(
    clippy::disallowed_methods,
    reason = "adapter: Nickel loads files and their imports"
)]

mod answers;
pub mod data;
mod defaults;
mod error;
mod evaluation;
pub mod generated;
pub mod lock;
mod lookups;
mod nickel;
mod outputs;
pub mod project;
mod proposals;
mod report;
mod sources;
pub mod state;
mod units;
mod unread;
mod unset;

pub use answers::Known;
pub use defaults::{BadPackage, keep_marks};
pub use error::Error;
pub use evaluation::{Evaluated, Loaded};
pub use lookups::lookup_names;
pub use nickel::{INDEX, Nickel, data_at};
pub use outputs::BadOutput;
pub use report::{Finding, Label, Raised, Report, Role, Severity, SourceFile};
pub use sources::{BadManifest, BadRegistry, MANIFEST, manifest_in};
pub use units::BadUnit;
pub use unset::Unfilled;
