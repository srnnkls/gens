//! What a registry says of itself.

use alloc::collections::BTreeMap;
use alloc::string::String;

use crate::{Inside, Registry, RegistryName};

/// What a `gens.ncl` says as a registry's manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// What the registry calls itself.
    pub name: Option<RegistryName>,
    /// The oldest gens it works with, as written.
    pub gens: Option<String>,
    /// The directory of each entry it names.
    pub packages: BTreeMap<String, Inside>,
    /// The registries it imports.
    pub registries: BTreeMap<RegistryName, Registry>,
}

/// What a registry's directory holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    /// Its manifest; an empty one when the directory has none.
    pub manifest: Manifest,
    /// Whether it has a `main.ncl`.
    pub has_index: bool,
}

/// How a registry holds its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entries {
    /// Each in a directory its manifest names.
    Packages(BTreeMap<String, Inside>),
    /// All in its own `main.ncl`.
    Index,
}

impl Entries {
    pub(crate) fn of(packages: BTreeMap<String, Inside>, has_index: bool) -> Option<Self> {
        if !packages.is_empty() {
            Some(Self::Packages(packages))
        } else if has_index {
            Some(Self::Index)
        } else {
            None
        }
    }
}
