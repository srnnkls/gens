//! What gens last wrote, kept between runs in `.gens/state.ncl`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use meros::{Record, UnitKey};
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::data;
use crate::unit::{Container, Keys, Lineage, Origin, ProjectFile, Provenance, Source, UnitPath};

const STATE: &str = ".gens/state.ncl";
const HEADER: &str =
    "Written by gens sync: what it wrote into each file, and where each value came from.";

/// What was last written in one file: meros's record, the origin of each unit, the registry
/// each package came from, who set each unit's value where the registry did not, the containers
/// the units lay in, which tell what the project added in them, and the units gens adopted as the
/// file held them, recorded but not yet written; or the file's whole text. A file gens created
/// goes once nothing gens wrote is left in it.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Written {
    #[serde(default, skip_serializing_if = "unrecorded")]
    pub(crate) record: Record,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) origins: BTreeMap<UnitPath, Origin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) registries: BTreeMap<String, Provenance>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) sources: BTreeMap<UnitPath, Source>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) containers: BTreeMap<Keys, Container>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) adopted: BTreeSet<UnitPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<WrittenText>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) created: bool,
}

/// A file written whole: the hash of the text written, whether it was seeded or adopted as the
/// file held it, where it is defined and who set it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WrittenText {
    pub(crate) hash: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) seeded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) adopted: bool,
    pub(crate) origin: Origin,
    #[serde(default)]
    pub(crate) source: Source,
}

fn unrecorded(record: &Record) -> bool {
    record.entries.is_empty()
}

impl Written {
    /// Where the file written whole came from.
    pub(crate) fn text_lineage(&self) -> Option<Lineage> {
        let text = self.text.as_ref()?;
        Some(Lineage {
            origin: text.origin.clone(),
            registry: self.registries.get(text.origin.package()).cloned(),
            source: text.source,
        })
    }

    /// Records the units of `more` too, each in place of those recorded at or inside it.
    fn absorb(&mut self, more: Self) {
        let inside = |key: &UnitKey| {
            let mut around = more.record.entries.keys();
            around.any(|around| key.segments().starts_with(around.segments()))
        };
        self.record.entries.retain(|key, _| !inside(key));
        self.record.comments.retain(|key, _| !inside(key));
        let covered = |unit: &UnitPath| more.origins.keys().any(|around| around.covers(unit));
        self.origins.retain(|unit, _| !covered(unit));
        self.sources.retain(|unit, _| !covered(unit));
        self.adopted.retain(|unit| !covered(unit));

        self.record.scheme = more.record.scheme;
        self.record.entries.extend(more.record.entries);
        self.record.comments.extend(more.record.comments);
        self.origins.extend(more.origins);
        self.registries.extend(more.registries);
        self.sources.extend(more.sources);
        self.containers.extend(more.containers);
        self.adopted.extend(more.adopted);
        self.text = None;
    }

    /// Where a written unit, or the value it was written in, came from.
    pub(crate) fn lineage(&self, unit: &UnitPath) -> Option<Lineage> {
        let (unit, origin) = self
            .origins
            .get_key_value(unit)
            .or_else(|| self.origins.iter().find(|(whole, _)| whole.covers(unit)))?;
        Some(Lineage {
            origin: origin.clone(),
            registry: self.registries.get(origin.package()).cloned(),
            source: self.sources.get(unit).copied().unwrap_or_default(),
        })
    }
}

/// What was last written, per file.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct State(BTreeMap<ProjectFile, Written>);

impl State {
    pub(crate) fn get(&self, file: &ProjectFile) -> Option<&Written> {
        self.0.get(file)
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = &ProjectFile> {
        self.0.keys()
    }

    pub(crate) fn insert(&mut self, file: ProjectFile, written: Written) {
        self.0.insert(file, written);
    }

    /// Records the units `more` holds of a file beside those recorded there.
    pub(crate) fn absorb(&mut self, file: ProjectFile, more: Written) {
        self.0.entry(file).or_default().absorb(more);
    }

    /// Holds of a file what `before` did.
    pub(crate) fn revert(&mut self, file: &ProjectFile, before: &Self) {
        self.0.remove(file);
        if let Some(written) = before.get(file) {
            self.insert(file.clone(), written.clone());
        }
    }

    /// Where a written unit, or the value it was written in, came from.
    pub(crate) fn lineage(&self, file: &ProjectFile, unit: &UnitPath) -> Option<Lineage> {
        self.0.get(file)?.lineage(unit)
    }
}

impl IntoIterator for State {
    type Item = (ProjectFile, Written);
    type IntoIter = std::collections::btree_map::IntoIter<ProjectFile, Written>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl FromIterator<(ProjectFile, Written)> for State {
    fn from_iter<I: IntoIterator<Item = (ProjectFile, Written)>>(files: I) -> Self {
        Self(files.into_iter().collect())
    }
}

pub(crate) fn load(root: &Path) -> Result<State> {
    Ok(data::read(&root.join(STATE))?.unwrap_or_default())
}

pub(crate) fn save(root: &Path, state: &State) -> Result<()> {
    data::write(&root.join(STATE), HEADER, state)
}

/// Whether two states are stored as the same text.
pub(crate) fn same(state: &State, other: &State) -> Result<bool> {
    Ok(data::print(state)? == data::print(other)?)
}
