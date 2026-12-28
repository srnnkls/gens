//! The registries a `gens.ncl` names: their sources, their pins, and which import which.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_debug_implementations)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod commit;
mod graph;
mod lock;
mod manifest;
mod name;
mod path;
mod range;
mod source;
mod version;
mod walk;

pub use commit::{Commit, NotACommit};
pub use graph::{Found, Graph, Import};
pub use lock::{Lock, Moved, Naming, NotGit, Pin, Pins, Resolution, Resolved, Scope};
pub use manifest::{Contents, Entries, Manifest};
pub use name::{CORE, GENERATED, MIN_VERSION, RegistryKey, RegistryName, Reserved};
pub use path::{Below, Dir, FilePath, Inside, LocalPath, NoFile, NotAbsolute, Outside};
pub use range::{NotARange, VersionRange};
pub use source::{
    Fields, Forges, GitUrl, NotARegistry, NotARevision, NotAUrl, Ref, Registry, Revision, Source,
};
pub use version::{MinVersion, NeedsNewer, NotAVersion, Oldest, Unfit};
pub use walk::{
    Asker, CheckingOut, LockChange, LookingUp, Project, Reading, Resolving, Roots, Step, WalkError,
};
