//! What gens wrote last into each of a project's files.

use std::collections::{BTreeMap, btree_map};
use std::fmt;
use std::str::FromStr;

use meros::{Record, UnitKey};
use sha2::{Digest, Sha256};

use crate::file::{DataFormat, ProjectFile};
use crate::origin::{Lineage, Origin, PackageName, Provenance, Reach, Source};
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
    /// meros's record of the units.
    pub record: Record,
    /// Where each unit came from.
    pub units: BTreeMap<UnitPath, WrittenUnit>,
    /// The registry each package came from.
    pub registries: BTreeMap<PackageName, Provenance>,
    /// The tables and lists the units lay in, which tell what the project added in them.
    pub containers: BTreeMap<Keys, Container>,
    /// Whether gens created the file, which goes once nothing gens wrote is left in it.
    pub created: bool,
}

/// Where a unit gens wrote came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenUnit {
    /// Where its value was defined.
    pub origin: Origin,
    /// Who set its value.
    pub source: Source,
    /// How gens came to hold it.
    pub acquired: Acquired,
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

/// The SHA-256 of a file's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextHash([u8; 32]);

/// A text that is no SHA-256 in hex.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a SHA-256 hash, 64 hex digits")]
pub struct NotAHash(String);

impl TextHash {
    /// The hash of a text.
    #[must_use]
    pub fn of(text: &[u8]) -> Self {
        Self(Sha256::digest(text).into())
    }
}

impl FromStr for TextHash {
    type Err = NotAHash;

    fn from_str(text: &str) -> Result<Self, NotAHash> {
        let malformed = || NotAHash(text.to_owned());
        let digits = text.as_bytes();
        if digits.len() != 64 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(malformed());
        }
        let mut hash = [0; 32];
        for (byte, at) in hash.iter_mut().zip((0..64).step_by(2)) {
            *byte = u8::from_str_radix(&text[at..at + 2], 16).map_err(|_| malformed())?;
        }
        Ok(Self(hash))
    }
}

impl fmt::Display for TextHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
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

impl WrittenValues {
    /// Records the units of `more` too, each in place of those recorded at or inside it.
    fn absorb(&mut self, more: Self) {
        let inside = |key: &UnitKey| {
            let mut around = more.record.entries.keys();
            around.any(|around| key.segments().starts_with(around.segments()))
        };
        self.record.entries.retain(|key, _| !inside(key));
        self.record.comments.retain(|key, _| !inside(key));
        self.units
            .retain(|unit, _| !more.units.keys().any(|around| around.covers(unit)));

        self.record.scheme = more.record.scheme;
        self.record.entries.extend(more.record.entries);
        self.record.comments.extend(more.record.comments);
        self.units.extend(more.units);
        self.registries.extend(more.registries);
        self.containers.extend(more.containers);
    }

    /// The unit recorded at an address, or the one the address lies in.
    fn around(&self, unit: &UnitPath) -> Option<&WrittenUnit> {
        self.units.get(unit).or_else(|| {
            let mut around = self.units.iter().filter(|(whole, _)| whole.covers(unit));
            around.next().map(|(_, written)| written)
        })
    }

    /// Where a written unit, or the value it was written in, came from.
    #[must_use]
    pub fn lineage(&self, unit: &UnitPath) -> Option<Lineage> {
        let written = self.around(unit)?;
        Some(Lineage {
            origin: written.origin.clone(),
            reach: Reach::Direct,
            registry: self.registries.get(written.origin.package()).cloned(),
            source: written.source,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_reads_back_from_its_hex_digits() {
        let hash = TextHash::of(b"abc");
        let hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(hash.to_string(), hex);
        assert_eq!(hex.parse(), Ok(hash));
        assert_eq!(hex.to_uppercase().parse(), Ok(hash));
        for text in ["", "ba78", &format!("{hex}00"), &hex.replace('b', "g")] {
            assert!(text.parse::<TextHash>().is_err(), "{text}");
        }
        assert!("é".repeat(32).parse::<TextHash>().is_err());
    }
}
