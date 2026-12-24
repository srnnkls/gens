//! The commits a project pins its git registries to.

use alloc::collections::{BTreeMap, BTreeSet, btree_map};
use core::fmt;

use crate::{Commit, Registry, RegistryKey, RegistryName, Source};

/// A git registry as declared, and the commit it is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// Where the registry comes from.
    pub source: Source,
    /// The commit it is pinned to.
    pub commit: Commit,
}

/// The pin of each git registry a project uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lock(BTreeMap<RegistryKey, Pin>);

impl Lock {
    /// A registry's pin, whatever source it was pinned for.
    #[must_use]
    pub fn get(&self, key: &RegistryKey) -> Option<&Pin> {
        self.0.get(key)
    }

    /// The commit a registry is pinned to, when it was pinned for this source.
    #[must_use]
    pub fn commit(&self, key: &RegistryKey, source: &Source) -> Option<&Commit> {
        self.0
            .get(key)
            .filter(|pin| pin.source == *source)
            .map(|pin| &pin.commit)
    }

    /// Pins a registry.
    pub fn insert(&mut self, key: RegistryKey, pin: Pin) {
        self.0.insert(key, pin);
    }

    /// Whether no registry is pinned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The pins, by key.
    pub fn iter(&self) -> btree_map::Iter<'_, RegistryKey, Pin> {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a Lock {
    type Item = (&'a RegistryKey, &'a Pin);
    type IntoIter = btree_map::Iter<'a, RegistryKey, Pin>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl FromIterator<(RegistryKey, Pin)> for Lock {
    fn from_iter<I: IntoIterator<Item = (RegistryKey, Pin)>>(pins: I) -> Self {
        Self(pins.into_iter().collect())
    }
}

/// Which pins a command may move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pins {
    /// Keeps every pin that still matches its declaration; pins the others.
    Keep,
    /// Keeps every pin; a registry without a matching pin is an error.
    Locked,
    /// Keeps every pin and fetches nothing; a commit not fetched yet is an error too.
    Offline,
    /// Moves pins to their revisions' current commits; keeps the others.
    Move(Scope),
}

/// The registries whose pins move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every registry.
    Every,
    /// The registries a project calls by these names, and those they lead to.
    Named(BTreeSet<RegistryName>),
}

/// A name `gens.ncl` declares no git registry by.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("gens.ncl declares no git registry {0}")]
pub struct NotGit(RegistryName);

impl Scope {
    /// The named git registries of a project, or every one when none is named.
    ///
    /// # Errors
    /// A name is no git registry the project declares.
    pub fn of(
        names: BTreeSet<RegistryName>,
        declared: &BTreeMap<RegistryName, Registry>,
    ) -> Result<Self, NotGit> {
        let stranger = names
            .iter()
            .find(|name| !matches!(declared.get(*name), Some(Registry::Git(_))));
        match stranger {
            Some(name) => Err(NotGit(name.clone())),
            None if names.is_empty() => Ok(Self::Every),
            None => Ok(Self::Named(names)),
        }
    }

    /// Whether a registry's pin moves.
    #[must_use]
    pub fn covers(&self, key: &RegistryKey) -> bool {
        match self {
            Self::Every => true,
            Self::Named(names) => names.iter().any(|name| key.is_within(name)),
        }
    }
}

/// A registry's pin before and after an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The registry.
    pub key: RegistryKey,
    /// The commit it was pinned to, if any.
    pub from: Option<Commit>,
    /// The commit it is pinned to now.
    pub to: Commit,
}

impl fmt::Display for Moved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { key, from, to } = self;
        match from {
            None => write!(f, "{key}: pinned to {}", to.short()),
            Some(from) if from == to => write!(f, "{key}: {} is current", to.short()),
            Some(from) => write!(f, "{key}: {} → {}", from.short(), to.short()),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;
    use crate::{GitUrl, Revision};

    fn declared() -> BTreeMap<RegistryName, Registry> {
        let source = Source {
            url: GitUrl::from("https://example.com/loqui".to_string()),
            revision: Revision::Default,
            dir: None,
        };
        BTreeMap::from([
            ("loqui".into(), Registry::Git(source)),
            ("local".into(), Registry::Path("../local".into())),
        ])
    }

    #[test]
    fn an_update_names_git_registries_of_the_project() {
        let scope = Scope::of(BTreeSet::from(["loqui".into()]), &declared()).unwrap();
        assert!(scope.covers(&"loqui/base".into()));
        assert!(!scope.covers(&"local/base".into()));
        for name in ["local", "nowhere"] {
            let refused = Scope::of(BTreeSet::from(["loqui".into(), name.into()]), &declared());
            assert_eq!(
                refused.unwrap_err().to_string(),
                ["gens.ncl declares no git registry ", name].concat()
            );
        }
    }

    #[test]
    fn an_update_naming_none_moves_every_pin() {
        let scope = Scope::of(BTreeSet::new(), &declared()).unwrap();
        assert!(scope.covers(&"local/base".into()));
    }
}
