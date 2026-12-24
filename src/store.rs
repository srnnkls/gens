//! Writes what gens keeps of a project between runs: its pins and what it last wrote.

use std::path::Path;

use gens_nickel::{
    lock::{self, LOCK},
    state::{self, STATE},
};
use gens_outputs::State;
use gens_registries::LockChange;

use crate::Result;
use crate::change;

pub(crate) fn change_lock(root: &Path, change: &LockChange) -> Result<()> {
    match change {
        LockChange::Keep => Ok(()),
        LockChange::Remove => gens_files::remove(root, &root.join(LOCK))
            .map_err(|why| format!("{LOCK}: {why}").into()),
        LockChange::Replace(lock) => change::replace(root, LOCK, &lock::text(lock)?),
    }
}

pub(crate) fn save(root: &Path, state: &State) -> Result<()> {
    change::replace(root, STATE, &state::text(state)?)
}
