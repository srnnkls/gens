//! What gens last wrote, kept between runs in `.gens/state.ncl`.

use std::collections::BTreeMap;
use std::path::Path;

use meros::Record;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::data;
use crate::unit::{Container, Lineage, Origin, ProjectFile, Provenance, Source, UnitPath};

const STATE: &str = ".gens/state.ncl";
const HEADER: &str =
    "Written by gens sync: what it wrote into each file, and where each value came from.";

/// What was last written in one file: meros's record, the origin of each unit, the registry
/// each package came from, who set each unit's value where the registry did not, and the
/// containers the units lay in, which meros needs again to retire them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Written {
    pub(crate) record: Record,
    pub(crate) origins: BTreeMap<UnitPath, Origin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) registries: BTreeMap<String, Provenance>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) sources: BTreeMap<UnitPath, Source>,
    #[serde(default)]
    pub(crate) containers: BTreeMap<UnitPath, Container>,
}

impl Written {
    /// Where a written unit, or the list it is an element of, came from.
    pub(crate) fn lineage(&self, unit: &UnitPath) -> Option<Lineage> {
        let (unit, origin) = [unit.clone(), unit.declared()]
            .into_iter()
            .find_map(|unit| self.origins.get(&unit).map(|origin| (unit, origin)))?;
        Some(Lineage {
            origin: origin.clone(),
            registry: self.registries.get(origin.package()).cloned(),
            source: self.sources.get(&unit).copied().unwrap_or_default(),
        })
    }
}

/// What was last written, per file.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct State(BTreeMap<ProjectFile, Written>);

impl State {
    pub(crate) fn get(&self, file: &ProjectFile) -> Option<&Written> {
        self.0.get(file)
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = &ProjectFile> {
        self.0.keys()
    }

    pub(crate) fn remove(&mut self, file: &ProjectFile) -> Option<Written> {
        self.0.remove(file)
    }

    /// Where a written unit, or the list it is an element of, came from.
    pub(crate) fn lineage(&self, file: &ProjectFile, unit: &UnitPath) -> Option<Lineage> {
        self.0.get(file)?.lineage(unit)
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
