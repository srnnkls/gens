//! `gens.lock`: the commit each git registry a project uses is pinned to.

use std::collections::BTreeMap;
use std::path::Path;

use gens_registries::{Inside, Lock, NotACommit, Pin, Ref, RegistryKey, Resolution, Resolved};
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
    version: Option<String>,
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
        let Pin { url, dir, resolved } = pin;
        let Resolved { resolution, commit } = resolved;
        let (mut version, mut branch, mut tag, mut rev) = (None, None, None, None);
        match resolution {
            Resolution::Ref(Ref::Default) => {}
            Resolution::Ref(Ref::Branch(name)) => branch = Some(name.clone()),
            Resolution::Ref(Ref::Tag(name)) => tag = Some(name.clone()),
            Resolution::Ref(Ref::Commit(commit)) => rev = Some(commit.to_string()),
            Resolution::Version { range, tag: picked } => {
                version = Some(range.to_string());
                tag = Some(picked.clone());
            }
        }
        Self {
            git: url.to_string(),
            version,
            branch,
            tag,
            rev,
            dir: dir.as_ref().map(Inside::to_string),
            commit: commit.to_string(),
        }
    }
}

impl PinRecord {
    /// The pin, unless no `gens.ncl` can declare its source.
    fn pin(self) -> Option<Result<Pin, NotACommit>> {
        let Self {
            git,
            version,
            branch,
            tag,
            rev,
            dir,
            commit,
        } = self;
        let resolution = match (version, branch, tag, rev) {
            (None, branch, tag, rev) => Resolution::Ref(Ref::named(branch, tag, rev).ok()?),
            (Some(range), None, Some(tag), None) => Resolution::Version {
                range: range.parse().ok()?,
                tag,
            },
            (Some(_), _, _, _) => return None,
        };
        let dir = dir.map(Inside::try_from).transpose().ok()?;
        Some(commit.parse().map(|commit| Pin {
            url: git.into(),
            dir,
            resolved: Resolved { resolution, commit },
        }))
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
        let key = RegistryKey::from(key);
        Some(match record.pin()? {
            Ok(pin) => Ok((key, pin)),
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

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_stored_lock_is_written_back_unchanged() -> TestResult {
        for stored in ["0.4.2", "range"] {
            let stored = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/stored")
                .join(stored);
            let lock = read(&stored)?.ok_or("no lock")?;
            assert_eq!(text(&lock)?, fs::read_to_string(stored.join(LOCK))?);
        }
        Ok(())
    }

    fn record(version: Option<&str>, tag: Option<&str>, rev: Option<&str>) -> PinRecord {
        PinRecord {
            git: "https://example.com/a".to_owned(),
            version: version.map(str::to_owned),
            branch: None,
            tag: tag.map(str::to_owned),
            rev: rev.map(str::to_owned),
            dir: None,
            commit: "0".repeat(40),
        }
    }

    #[test]
    fn a_tag_beside_a_range_is_the_one_it_picked() -> TestResult {
        let resolution = |record: PinRecord| match record.pin() {
            Some(Ok(pin)) => Ok(pin.resolved.resolution),
            pin => Err(format!("{pin:?}")),
        };
        assert_eq!(
            resolution(record(Some("0.3"), Some("v0.3.0"), None))?,
            Resolution::Version {
                range: "0.3".parse()?,
                tag: "v0.3.0".to_owned(),
            }
        );
        assert_eq!(
            resolution(record(None, Some("v0.3.0"), None))?,
            Resolution::Ref(Ref::Tag("v0.3.0".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn a_range_without_its_tag_is_no_pin() {
        let commit = "0".repeat(40);
        for damaged in [
            record(Some("0.3"), None, None),
            record(Some("0.3 0.4"), Some("v0.3.0"), None),
            record(Some("0.3"), Some("v0.3.0"), Some(&commit)),
            record(Some("0.3"), None, Some(&commit)),
        ] {
            assert!(damaged.pin().is_none());
        }
    }
}
