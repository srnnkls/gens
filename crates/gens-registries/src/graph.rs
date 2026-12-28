//! The registries a project uses, and which import which.

use alloc::collections::{BTreeMap, BTreeSet, btree_map};
use alloc::vec::Vec;

use crate::{Dir, Entries, Lock, MinVersion, Moved, RegistryKey, RegistryName, Resolved, Scope};

/// A registry a project uses, where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The registry's directory.
    pub dir: Dir,
    /// The commit it was checked out at, in a git repository.
    pub resolved: Option<Resolved>,
    /// The oldest gens it works with.
    pub gens: Option<MinVersion>,
    /// How it holds its entries.
    pub entries: Entries,
    /// The directory of the registry each of its imports finds.
    pub imports: BTreeMap<RegistryName, Dir>,
}

/// Every registry a project uses, gens's core library among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    pub(crate) core: Dir,
    pub(crate) registries: BTreeMap<RegistryKey, Found>,
    pub(crate) declared: BTreeSet<RegistryKey>,
}

/// An import of one registry by another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Import<'a> {
    /// The importing registry's directory.
    pub from: &'a Dir,
    /// The name it imports the other by.
    pub name: &'a RegistryName,
    /// The imported registry's directory.
    pub to: &'a Dir,
}

impl Graph {
    /// The registries, by key.
    pub fn iter(&self) -> btree_map::Iter<'_, RegistryKey, Found> {
        self.registries.iter()
    }

    /// The registry with a key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Found> {
        self.registries.get(key)
    }

    /// The directory of gens's core library.
    #[must_use]
    pub fn core(&self) -> &Dir {
        &self.core
    }

    /// The newest gens that the `project` or a registry it uses needs.
    #[must_use]
    pub fn needed<'a>(&'a self, project: Option<&'a MinVersion>) -> Option<&'a MinVersion> {
        let registries = self.registries.values();
        let needed = registries.filter_map(|found| found.gens.as_ref());
        MinVersion::newest(project.into_iter().chain(needed))
    }

    /// Whether the project's `gens.ncl` declares a registry.
    #[must_use]
    pub fn declares(&self, key: &RegistryKey) -> bool {
        self.declared.contains(key)
    }

    /// The registries the project's own files import, the core library among them.
    pub fn top_level(&self) -> impl Iterator<Item = (&RegistryKey, &Dir)> {
        self.registries
            .iter()
            .filter(|(key, _)| key.is_top_level())
            .map(|(key, found)| (key, &found.dir))
    }

    /// The registries that registries import.
    pub fn imports(&self) -> impl Iterator<Item = Import<'_>> {
        self.registries.values().flat_map(|found| {
            found.imports.iter().map(|(name, to)| Import {
                from: &found.dir,
                name,
                to,
            })
        })
    }

    /// Where the pins in `scope` were before, and where they are now.
    #[must_use]
    pub fn moved(&self, before: &Lock, scope: &Scope) -> Vec<Moved> {
        self.registries
            .iter()
            .filter(|(key, _)| scope.covers(key))
            .filter_map(|(key, found)| {
                Some(Moved {
                    key: key.clone(),
                    from: before.get(key).map(|pin| pin.resolved.clone()),
                    to: found.resolved.clone()?,
                    newer: None,
                })
            })
            .collect()
    }
}

impl<'a> IntoIterator for &'a Graph {
    type Item = (&'a RegistryKey, &'a Found);
    type IntoIter = btree_map::Iter<'a, RegistryKey, Found>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
