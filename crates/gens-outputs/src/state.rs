//! What gens wrote last into each of a project's files.

use alloc::collections::{BTreeMap, BTreeSet, btree_map};
use alloc::string::String;
use alloc::vec::Vec;

use crate::comment::Comment;
use crate::file::{DataFormat, ProjectFile};
use crate::hash::TextHash;
use crate::origin::{Lineage, Origin, PackageName, Provenance, Reach, Source};
use crate::record::{Entry, Record, UnitKey};
use crate::unit::{Container, Keys, UnitPath};

/// What gens wrote last, per file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct State(BTreeMap<ProjectFile, Written>);

/// What gens wrote last into one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// Values beside the project's own.
    Values(WrittenValues),
    /// The whole file.
    Whole(WrittenText),
}

/// The values gens wrote last into one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenValues {
    /// How the file is written.
    pub format: DataFormat,
    /// The units.
    pub units: BTreeMap<UnitPath, WrittenUnit>,
    /// What is recorded at keys gens writes no unit at, as inside a table of a keyed list.
    pub unaddressed: BTreeMap<UnitKey, Entry>,
    /// The comments gens wrote, by the unit they sit in.
    pub comments: BTreeMap<UnitKey, Vec<Comment>>,
    /// The tables and lists gens created around its units, which go once nothing is left in them.
    pub made: BTreeSet<UnitKey>,
    /// The registry each package came from.
    pub registries: BTreeMap<PackageName, Provenance>,
    /// The tables and lists the units lay in, which tell what the project added in them.
    pub containers: BTreeMap<Keys, Container>,
    /// Whether gens created the file, which goes once nothing gens wrote is left in it.
    pub created: bool,
}

/// A unit gens wrote last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenUnit {
    /// The hash of its value, and whether gens owns it or only seeded it.
    pub entry: Entry,
    /// Where it came from.
    pub from: Whence,
}

/// Where a unit gens wrote came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whence {
    /// Recorded beside the unit.
    Recorded {
        /// Where its value was defined.
        origin: Origin,
        /// Who set its value.
        source: Source,
        /// How gens came to hold it.
        acquired: Acquired,
    },
    /// Unknown: a gens before 0.4.1 left it out for keys holding quotes or brackets.
    Unrecorded,
}

/// How gens came to hold a value as its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acquired {
    /// By writing it.
    Wrote,
    /// As the file held it; this lasts until gens writes it.
    Adopted,
}

/// A file gens wrote whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenText {
    /// How gens keeps it.
    pub kept: Kept,
    /// Where its text was defined.
    pub origin: Origin,
    /// The registry the package came from.
    pub registry: Option<Provenance>,
    /// Who set its text.
    pub source: Source,
}

/// How gens keeps a file written whole, with what it takes to tell the project's edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// Gens's while its text has this hash.
    Written(TextHash),
    /// Gens's while its text has this hash, which it had before gens wrote it.
    Adopted(TextHash),
    /// Gens's until its text has another hash than this, then the project's.
    Seeded(TextHash),
    /// Edited by the project; gens merges into it what the package changes in this text.
    Merged(String),
}

impl Kept {
    /// The hash of the package's text gens last wrote, adopted or merged.
    #[must_use]
    pub fn hash(&self) -> TextHash {
        match self {
            Self::Written(hash) | Self::Adopted(hash) | Self::Seeded(hash) => *hash,
            Self::Merged(base) => TextHash::of(base.as_bytes()),
        }
    }
}

impl WrittenText {
    /// Where the file came from.
    #[must_use]
    pub fn lineage(&self) -> Lineage {
        Lineage {
            origin: self.origin.clone(),
            reach: Reach::Direct,
            registry: self.registry.clone(),
            source: self.source,
        }
    }
}

impl WrittenUnit {
    /// How gens came to hold it.
    #[must_use]
    pub fn acquired(&self) -> Acquired {
        match self.from {
            Whence::Recorded { acquired, .. } => acquired,
            Whence::Unrecorded => Acquired::Wrote,
        }
    }

    fn defined(&self) -> Option<(&Origin, Source)> {
        match &self.from {
            Whence::Recorded { origin, source, .. } => Some((origin, *source)),
            Whence::Unrecorded => None,
        }
    }
}

impl WrittenValues {
    /// The record of the units.
    #[must_use]
    pub fn record(&self) -> Record {
        let units = self.units.iter();
        let unaddressed = self.unaddressed.iter();
        Record {
            entries: units
                .map(|(unit, written)| (unit.into(), written.entry))
                .chain(unaddressed.map(|(key, entry)| (key.clone(), *entry)))
                .collect(),
            made: self.made.clone(),
            comments: self.comments.clone(),
        }
    }

    /// Whether nothing gens wrote is recorded.
    pub(crate) fn is_empty(&self) -> bool {
        self.units.is_empty() && self.unaddressed.is_empty()
    }

    /// Records the units of `more` too, each in place of those recorded at or inside it.
    fn absorb(&mut self, more: Self) {
        let around: Vec<UnitKey> = more.units.keys().map(UnitKey::from).collect();
        let inside = |key: &UnitKey| around.iter().any(|around| around.covers(key));
        self.units
            .retain(|unit, _| !more.units.keys().any(|around| around.covers(unit)));
        self.unaddressed.retain(|key, _| !inside(key));
        self.comments.retain(|key, _| !inside(key));

        self.units.extend(more.units);
        self.comments.extend(more.comments);
        self.registries.extend(more.registries);
        self.containers.extend(more.containers);
    }

    /// Where a written unit, or the value it was written in, came from.
    #[must_use]
    pub fn lineage(&self, unit: &UnitPath) -> Option<Lineage> {
        let own = self.units.get(unit).and_then(WrittenUnit::defined);
        let (origin, source) = own.or_else(|| {
            let mut around = self.units.iter().filter(|(whole, _)| whole.covers(unit));
            around.find_map(|(_, written)| written.defined())
        })?;
        Some(Lineage {
            origin: origin.clone(),
            reach: Reach::Direct,
            registry: self.registries.get(origin.package()).cloned(),
            source,
        })
    }
}

impl State {
    /// What gens wrote last into a file.
    #[must_use]
    pub fn get(&self, file: &ProjectFile) -> Option<&Written> {
        self.0.get(file)
    }

    /// The values gens wrote last into a file.
    #[must_use]
    pub fn values(&self, file: &ProjectFile) -> Option<&WrittenValues> {
        match self.get(file)? {
            Written::Values(values) => Some(values),
            Written::Whole(_) => None,
        }
    }

    /// The file as gens last wrote it whole.
    #[must_use]
    pub fn whole(&self, file: &ProjectFile) -> Option<&WrittenText> {
        match self.get(file)? {
            Written::Values(_) => None,
            Written::Whole(text) => Some(text),
        }
    }

    /// What gens wrote last, file by file.
    pub fn iter(&self) -> btree_map::Iter<'_, ProjectFile, Written> {
        self.0.iter()
    }

    /// Records what gens wrote into a file.
    pub fn insert(&mut self, file: ProjectFile, written: Written) {
        self.0.insert(file, written);
    }

    /// Records the units `more` holds of a file beside those recorded there.
    pub fn absorb(&mut self, file: ProjectFile, more: WrittenValues) {
        match self.0.get_mut(&file) {
            Some(Written::Values(values)) => values.absorb(more),
            Some(Written::Whole(_)) | None => self.insert(file, Written::Values(more)),
        }
    }

    /// Holds of a file what `before` did.
    pub fn revert(&mut self, file: &ProjectFile, before: &Self) {
        match before.get(file) {
            Some(written) => self.insert(file.clone(), written.clone()),
            None => {
                self.0.remove(file);
            }
        }
    }
}

impl<'s> IntoIterator for &'s State {
    type Item = (&'s ProjectFile, &'s Written);
    type IntoIter = btree_map::Iter<'s, ProjectFile, Written>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl IntoIterator for State {
    type Item = (ProjectFile, Written);
    type IntoIter = btree_map::IntoIter<ProjectFile, Written>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl FromIterator<(ProjectFile, Written)> for State {
    fn from_iter<I: IntoIterator<Item = (ProjectFile, Written)>>(files: I) -> Self {
        Self(files.into_iter().collect())
    }
}
