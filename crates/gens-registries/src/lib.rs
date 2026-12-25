//! The registries a `gens.ncl` names: their sources, their pins, and which import which.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]
#![cfg_attr(not(test), deny(clippy::wildcard_enum_match_arm))]
#![cfg_attr(not(test), deny(clippy::match_wildcard_for_single_variants))]
#![cfg_attr(
    not(test),
    deny(clippy::arithmetic_side_effects, clippy::as_conversions)
)]
#![cfg_attr(not(test), deny(clippy::indexing_slicing, clippy::string_slice))]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), deny(clippy::panic, clippy::unreachable))]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod commit;
mod graph;
mod lock;
mod manifest;
mod name;
mod path;
mod source;
mod version;
mod walk;

pub use commit::{Commit, NotACommit};
pub use graph::{Found, Graph, Import};
pub use lock::{Lock, Moved, Naming, NotGit, Pin, Pins, Scope};
pub use manifest::{Contents, Entries, Manifest};
pub use name::{CORE, GENERATED, MIN_VERSION, RegistryKey, RegistryName, Reserved};
pub use path::{Dir, Inside, LocalPath, NotAbsolute, Outside};
pub use source::{
    Fields, Forges, GitUrl, NotARegistry, NotARevision, NotAUrl, Registry, Revision, Source,
};
pub use version::{MinVersion, NeedsNewer, NotAVersion, Oldest, Unfit};
pub use walk::{
    CheckingOut, LockChange, LookingUp, Project, Reading, Resolving, Roots, Step, WalkError,
};
