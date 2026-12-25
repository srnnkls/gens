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

/// Records a state unless it is the one `recorded`: what else its file holds, as an older gens left
/// it, goes with the next change.
pub(crate) fn save(root: &Path, recorded: Option<&State>, state: &State) -> Result<()> {
    if recorded == Some(state) {
        return Ok(());
    }
    change::replace(root, STATE, &state::text(state)?)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_lock_file_goes_with_the_last_pin() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let written = r#"{
  registries.loqui = { git = "https://example.com/loqui", commit = "0123456789012345678901234567890123456789" },
}"#;
        fs::write(dir.path().join(LOCK), written)?;
        let pins = lock::read(dir.path())?.ok_or("no pins")?;
        change_lock(dir.path(), &LockChange::Replace(pins.clone()))?;
        change_lock(dir.path(), &LockChange::Keep)?;
        assert_eq!(lock::read(dir.path())?, Some(pins));
        change_lock(dir.path(), &LockChange::Remove)?;
        assert_eq!(lock::read(dir.path())?, None);
        Ok(())
    }
}
