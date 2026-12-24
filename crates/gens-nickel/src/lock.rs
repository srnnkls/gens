//! `gens.lock`: the commit each git registry a project uses is pinned to.

use std::collections::BTreeMap;
use std::path::Path;

use gens_registries::{GitUrl, Inside, Lock, NotACommit, Pin, RegistryKey, Revision, Source};
use serde::{Deserialize, Serialize};

use crate::data::{self, Printed, Unreadable};

/// The file a project's pins are kept in, below its root.
pub const LOCK: &str = "gens.lock";
const HEADER: &str =
    "Written by gens: the commit each git registry is pinned to. `gens update` moves pins.";

/// Why a project's `gens.lock` cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// It holds other data than gens writes.
    #[error(transparent)]
    Unreadable(#[from] Unreadable),
    /// A registry's pin is no commit.
    #[error("{LOCK}: registry {key}: {why}; delete its entry there, and a sync pins it anew")]
    Commit {
        /// The registry.
        key: RegistryKey,
        /// What is wrong with its pin.
        why: NotACommit,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct LockRecord {
    registries: BTreeMap<String, PinRecord>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PinRecord {
    git: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rev: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir: Option<String>,
    commit: String,
}

impl From<&Pin> for PinRecord {
    fn from(pin: &Pin) -> Self {
        let Pin { source, commit } = pin;
        let (mut branch, mut tag, mut rev) = (None, None, None);
        match &source.revision {
            Revision::Default => {}
            Revision::Branch(name) => branch = Some(name.clone()),
            Revision::Tag(name) => tag = Some(name.clone()),
            Revision::Commit(commit) => rev = Some(commit.to_string()),
        }
        Self {
            git: source.url.to_string(),
            branch,
            tag,
            rev,
            dir: source.dir.as_ref().map(Inside::to_string),
            commit: commit.to_string(),
        }
    }
}

impl PinRecord {
    /// The pinned source, unless no `gens.ncl` can declare it.
    fn source(&self) -> Option<Source> {
        let Self {
            git,
            branch,
            tag,
            rev,
            dir,
            commit: _,
        } = self;
        Some(Source {
            url: GitUrl::from(git.clone()),
            revision: Revision::named(branch.clone(), tag.clone(), rev.clone()).ok()?,
            dir: dir.clone().map(Inside::try_from).transpose().ok()?,
        })
    }
}

/// A project's pins, or nothing when it has no `gens.lock`.
///
/// # Errors
///
/// The file holds other data than gens writes.
pub fn read(root: &Path) -> Result<Option<Lock>, LockError> {
    let Some(LockRecord { registries }) = data::read(&root.join(LOCK))? else {
        return Ok(None);
    };
    let pins = registries.into_iter().filter_map(|(key, record)| {
        let source = record.source()?;
        let key = RegistryKey::from(key);
        Some(match record.commit.parse() {
            Ok(commit) => Ok((key, Pin { source, commit })),
            Err(why) => Err(LockError::Commit { key, why }),
        })
    });
    Ok(Some(pins.collect::<Result<BTreeMap<_, _>, _>>()?.into()))
}

/// The text of the `gens.lock` holding a project's pins.
///
/// # Errors
///
/// A URL has no Nickel form.
pub fn text(lock: &Lock) -> Printed<String> {
    let registries = lock
        .iter()
        .map(|(key, pin)| (key.to_string(), pin.into()))
        .collect();
    data::file(HEADER, &LockRecord { registries })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_lock_an_older_gens_wrote_is_written_back_unchanged()
    -> Result<(), Box<dyn std::error::Error>> {
        let stored = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stored/0.4.2");
        let lock = read(&stored)?.ok_or("no lock")?;
        assert_eq!(text(&lock)?, fs::read_to_string(stored.join(LOCK))?);
        Ok(())
    }
}
