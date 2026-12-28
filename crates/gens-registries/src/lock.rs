//! The commits a project pins its git registries to.

use alloc::collections::{BTreeMap, BTreeSet, btree_map};
use alloc::string::String;
use core::fmt;

use semver::Version;

use crate::range::tagged;
use crate::{
    Commit, GitUrl, Inside, Ref, Registry, RegistryKey, RegistryName, Revision, Source,
    VersionRange,
};

/// A git registry, and the commit it is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The repository.
    pub url: GitUrl,
    /// The registry's directory in the repository; its root when none is named.
    pub dir: Option<Inside>,
    /// The commit, and the revision it was pinned for.
    pub resolved: Resolved,
}

/// A commit a revision was resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// How the revision led to it.
    pub resolution: Resolution,
    /// The commit.
    pub commit: Commit,
}

/// How a revision led to a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// A ref named it.
    Ref(Ref),
    /// A range's newest tag named it.
    Version {
        /// The range.
        range: VersionRange,
        /// The tag.
        tag: String,
    },
}

impl Resolution {
    /// The same commit's resolution for a revision declared since, if that keeps the commit.
    pub(crate) fn kept_for(&self, revision: &Revision) -> Option<Self> {
        match (self, revision) {
            (Self::Ref(named), Revision::Ref(asked)) => {
                (named == asked).then(|| Self::Ref(asked.clone()))
            }
            (Self::Version { range: _, tag }, Revision::Version(range)) => {
                range.allows(tag).then(|| Self::Version {
                    range: range.clone(),
                    tag: tag.clone(),
                })
            }
            (Self::Ref(_), Revision::Version(_))
            | (Self::Version { range: _, tag: _ }, Revision::Ref(_)) => None,
        }
    }
}

impl Resolved {
    /// The version it was taken at; none for a branch, a commit or a tag that names no version.
    #[must_use]
    pub fn version(&self) -> Option<Version> {
        match &self.resolution {
            Resolution::Version { range: _, tag } | Resolution::Ref(Ref::Tag(tag)) => tagged(tag),
            Resolution::Ref(Ref::Default | Ref::Branch(_) | Ref::Commit(_)) => None,
        }
    }
}

impl fmt::Display for Resolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { resolution, commit } = self;
        match resolution {
            Resolution::Ref(_) => f.write_str(commit.short()),
            Resolution::Version { range: _, tag } => write!(f, "{} ({tag})", commit.short()),
        }
    }
}

/// Which commit of a git registry says what the registry calls itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Naming {
    /// The one pinned under its repository's name.
    Pinned {
        /// The registry, by its repository's name.
        key: RegistryKey,
        /// The commit.
        commit: Commit,
    },
    /// The one its revision names now.
    Current {
        /// The registry, by its repository's name.
        key: RegistryKey,
    },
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

    /// What a source resolves to by the registry's pin; none where the pin is not for it.
    #[must_use]
    pub fn resolved(&self, key: &RegistryKey, source: &Source) -> Option<Resolved> {
        let Source {
            url: asked,
            revision,
            dir: inside,
        } = source;
        let Pin { url, dir, resolved } = self.0.get(key)?;
        if (url, dir) != (asked, inside) {
            return None;
        }
        Some(Resolved {
            resolution: resolved.resolution.kept_for(revision)?,
            commit: resolved.commit.clone(),
        })
    }

    /// Where to read the name of a registry `gens.ncl` does not declare yet.
    #[must_use]
    pub fn naming(&self, source: &Source) -> Naming {
        let key = RegistryKey::from(source.url.repository());
        match self.resolved(&key, source) {
            Some(Resolved {
                resolution: _,
                commit,
            }) => Naming::Pinned { key, commit },
            None => Naming::Current { key },
        }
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

impl From<BTreeMap<RegistryKey, Pin>> for Lock {
    fn from(pins: BTreeMap<RegistryKey, Pin>) -> Self {
        Self(pins)
    }
}

/// Which pins a command may move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pins {
    /// Keeps every pin that still fits its declaration; pins the others.
    Keep,
    /// Keeps every pin; a registry without a fitting pin is an error.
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
        let stranger = names.iter().find(|name| match declared.get(*name) {
            Some(Registry::Git(_)) => false,
            Some(Registry::Path(_)) | None => true,
        });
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
    /// What it was pinned to, if it was.
    pub from: Option<Resolved>,
    /// What it is pinned to now.
    pub to: Resolved,
    /// The tag of a newer version, which its declaration does not take.
    pub newer: Option<String>,
}

impl Moved {
    /// The same move, naming its repository's newest version if that is newer than the pin's.
    #[must_use]
    pub fn beside(self, newest: Option<String>) -> Self {
        let pinned = self.to.version();
        let newer = newest.filter(|tag| pinned.is_some() && tagged(tag) > pinned);
        Self { newer, ..self }
    }
}

impl fmt::Display for Moved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            key,
            from,
            to,
            newer,
        } = self;
        match from {
            None => write!(f, "{key}: pinned to {to}"),
            Some(from) if from.commit == to.commit => write!(f, "{key}: {to} is current"),
            Some(from) => write!(f, "{key}: {from} → {to}"),
        }?;
        match newer {
            Some(tag) => write!(f, "; {tag} is available"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;

    use super::*;

    fn at(range: &str) -> Revision {
        Revision::Version(range.parse().unwrap())
    }

    fn picked(range: &str, tag: &str, digit: &str) -> Resolved {
        Resolved {
            resolution: Resolution::Version {
                range: range.parse().unwrap(),
                tag: tag.to_string(),
            },
            commit: digit.repeat(40).parse().unwrap(),
        }
    }

    fn declared() -> BTreeMap<RegistryName, Registry> {
        let source = Source {
            url: GitUrl::from("https://example.com/loqui".to_string()),
            revision: Revision::Ref(Ref::Default),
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
    fn a_registry_is_named_at_the_commit_pinned_for_its_source() {
        let Some(Registry::Git(source)) = declared().remove("loqui") else {
            panic!("loqui is a git registry");
        };
        let commit: Commit = "0".repeat(40).parse().unwrap();
        let mut lock = Lock::default();
        let key = RegistryKey::from("loqui");
        assert_eq!(lock.naming(&source), Naming::Current { key: key.clone() });
        let pin = Pin {
            url: source.url.clone(),
            dir: None,
            resolved: Resolved {
                resolution: Resolution::Ref(Ref::Default),
                commit: commit.clone(),
            },
        };
        lock.insert(key.clone(), pin);
        assert_eq!(
            lock.naming(&source),
            Naming::Pinned {
                key: key.clone(),
                commit
            }
        );
        let tagged = Source {
            revision: Revision::Ref(Ref::Tag("v1".to_string())),
            ..source
        };
        assert_eq!(lock.naming(&tagged), Naming::Current { key });
    }

    #[test]
    fn a_range_keeps_the_commit_of_a_tag_it_allows() {
        let pinned = picked("0.2", "v0.2.1", "1").resolution;
        for range in ["0.2", "^0.2", "0.2.1", ">=0.2, <0.4", "*"] {
            assert_eq!(
                pinned.kept_for(&at(range)),
                Some(picked(range, "v0.2.1", "1").resolution),
                "{range}"
            );
        }
        for range in ["0.2.2", "0.3", ">=0.1, <0.2.1"] {
            assert_eq!(pinned.kept_for(&at(range)), None, "{range}");
        }
    }

    #[test]
    fn a_ref_and_a_range_leading_to_one_tag_are_two_revisions() {
        let tag = Ref::Tag("v0.2.1".to_string());
        let pinned = picked("0.2", "v0.2.1", "1").resolution;
        assert_eq!(pinned.kept_for(&Revision::Ref(tag.clone())), None);
        assert_eq!(Resolution::Ref(tag).kept_for(&at("0.2")), None);
    }

    #[test]
    fn a_range_moves_from_one_tag_to_another() {
        let moved = |from, to| {
            Moved {
                key: "loqui".into(),
                from,
                to,
                newer: None,
            }
            .to_string()
        };
        let [old, new] = [("v0.2.0", "1"), ("v0.3.0", "2")]
            .map(|(tag, digit)| picked(">=0.2, <0.4", tag, digit));
        assert_eq!(
            moved(None, old.clone()),
            "loqui: pinned to 1111111 (v0.2.0)"
        );
        assert_eq!(
            moved(Some(old.clone()), new.clone()),
            "loqui: 1111111 (v0.2.0) → 2222222 (v0.3.0)"
        );
        assert_eq!(
            moved(Some(picked("0.2", "v0.2.0", "1")), old.clone()),
            "loqui: 1111111 (v0.2.0) is current"
        );
        let followed = Resolved {
            resolution: Resolution::Ref(Ref::Default),
            commit: new.commit,
        };
        assert_eq!(
            moved(Some(old), followed),
            "loqui: 1111111 (v0.2.0) → 2222222"
        );
    }

    #[test]
    fn a_move_names_a_newer_version_than_the_one_pinned() {
        let beside = |to: Resolved, newest: &str| {
            let moved = Moved {
                key: "loqui".into(),
                from: Some(to.clone()),
                to,
                newer: None,
            };
            moved.beside(Some(newest.to_string())).newer
        };
        let newer = |tag: &str| Some(tag.to_string());
        let ranged = || picked("0.2", "v0.2.10", "1");
        assert_eq!(beside(ranged(), "v0.3.0"), newer("v0.3.0"));
        assert_eq!(beside(ranged(), "0.2.11"), newer("0.2.11"));
        assert_eq!(beside(ranged(), "v0.2.10"), None);
        assert_eq!(beside(ranged(), "v0.2.9"), None);

        let at = |named| Resolved {
            resolution: Resolution::Ref(named),
            commit: ranged().commit,
        };
        let tag = |name: &str| at(Ref::Tag(name.to_string()));
        assert_eq!(beside(tag("v0.2.0"), "v0.3.0"), newer("v0.3.0"));
        assert_eq!(beside(tag("nightly"), "v0.3.0"), None);
        assert_eq!(beside(at(Ref::Default), "v0.3.0"), None);
    }

    #[test]
    fn an_update_names_the_newer_version_after_the_move() {
        let [old, new] =
            [("v0.2.0", "1"), ("v0.2.1", "2")].map(|(tag, digit)| picked("0.2", tag, digit));
        let printed = |from, to| {
            let newer = Some("v0.3.0".to_string());
            let key = "loqui".into();
            Moved {
                key,
                from,
                to,
                newer,
            }
            .to_string()
        };
        assert_eq!(
            printed(Some(old.clone()), old.clone()),
            "loqui: 1111111 (v0.2.0) is current; v0.3.0 is available"
        );
        assert_eq!(
            printed(Some(old), new),
            "loqui: 1111111 (v0.2.0) → 2222222 (v0.2.1); v0.3.0 is available"
        );
    }

    #[test]
    fn an_update_naming_none_moves_every_pin() {
        let scope = Scope::of(BTreeSet::new(), &declared()).unwrap();
        assert!(scope.covers(&"local/base".into()));
    }
}
