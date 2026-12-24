//! The registries a `gens.ncl` names: their sources, their pins, and which import which.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::wildcard_enum_match_arm)]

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
pub use lock::{Lock, Moved, NotGit, Pin, Pins, Scope};
pub use manifest::{Contents, Entries, Manifest};
pub use name::{CORE, GENERATED, MIN_VERSION, RegistryKey, RegistryName, Reserved};
pub use path::{Dir, Inside, LocalPath, NotAbsolute, Outside};
pub use source::{
    Fields, Forges, GitUrl, NotARegistry, NotARevision, NotAUrl, Registry, Revision, Source,
};
pub use version::{MinVersion, NeedsNewer, NotAVersion, Oldest, Unfit};
pub use walk::{
    CheckingOut, LockChange, LookingUp, Project, Reading, Resolved, Resolving, Roots, Step,
    WalkError,
};
