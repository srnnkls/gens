//! What gens last wrote, kept between runs in `.gens/state.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use meros::Record;
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::unit::{Container, Origin, ProjectFile, UnitPath};

const STATE: &str = ".gens/state.json";

/// What was last written in one file: meros's record, the origin of each unit, and the
/// containers the units lay in, which meros needs again to retire them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Written {
    pub(crate) record: Record,
    pub(crate) origins: BTreeMap<UnitPath, Origin>,
    #[serde(default)]
    pub(crate) containers: BTreeMap<UnitPath, Container>,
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

    /// The part that wrote a unit, or the list it is an element of.
    pub(crate) fn origin(&self, file: &ProjectFile, unit: &UnitPath) -> Option<&Origin> {
        let origins = &self.0.get(file)?.origins;
        origins.get(unit).or_else(|| origins.get(&unit.declared()))
    }
}

impl FromIterator<(ProjectFile, Written)> for State {
    fn from_iter<I: IntoIterator<Item = (ProjectFile, Written)>>(files: I) -> Self {
        Self(files.into_iter().collect())
    }
}

pub(crate) fn load(root: &Path) -> Result<State> {
    match fs::read(root.join(STATE)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn save(root: &Path, state: &State) -> Result<()> {
    let path = root.join(STATE);
    fs::create_dir_all(path.parent().ok_or("state path has a parent")?)?;
    fs::write(path, serde_json::to_vec_pretty(state)?)?;
    Ok(())
}
