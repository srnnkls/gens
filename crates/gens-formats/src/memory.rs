//! Files in memory: the values their bytes hold, and what a sync would do to them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gens_outputs::{
    DataFormat, HeldValues, Offer, Planned, ProjectFile, Record, Target, UnitKey, UnitPath,
};
use meros::{AdoptError, Current, Force, Policy, Snapshot};

use crate::convert;
use crate::error::Error;

/// A file in memory, read for the values to plan in it.
#[derive(Debug)]
pub struct InMemory {
    file: ProjectFile,
    format: DataFormat,
    path: PathBuf,
    snapshot: Snapshot,
}

impl InMemory {
    /// Reads the `bytes` of a target's file in the project at `root`, none when it is absent.
    ///
    /// # Errors
    ///
    /// Fails for bytes that cannot be read as the format, and for values it cannot hold.
    pub fn read(root: &Path, target: &Target, bytes: Option<&[u8]>) -> Result<Self, Error> {
        let read = convert::target_to_meros(root, target)?;
        Ok(Self {
            file: target.file.clone(),
            format: target.format,
            path: read.file.clone(),
            snapshot: meros::read_bytes(vec![(read, bytes.map(<[u8]>::to_vec))])?,
        })
    }

    /// What a sync would do to the file.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be edited.
    pub fn plan(&self) -> Result<Planned, Error> {
        let plan = meros::plan(&self.snapshot, &Force::Off)?;
        let planned = plan.targets().next();
        let planned = planned.ok_or_else(|| AdoptError::UnknownTarget {
            file: self.path.clone(),
        })?;
        convert::planned_from_meros(&self.file, self.format, planned)
    }

    /// The plan, with the values the file holds where the target addresses some.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be edited.
    pub fn offer(&self) -> Result<Offer, Error> {
        let planned = self.plan()?;
        let mut held = Vec::new();
        meros::adopt(&self.snapshot, &self.path, |key, value| {
            held.push((key.clone(), value.clone()));
            None
        })?;
        let held = held.into_iter();
        Ok(Offer {
            planned,
            held: held
                .map(|(key, value)| {
                    let key = convert::key_from_meros(&key)?;
                    Ok((key, convert::held_from_meros(value)))
                })
                .collect::<Result<_, Error>>()?,
        })
    }

    /// The target's record with the values the file holds at the `chosen` keys.
    ///
    /// # Errors
    ///
    /// Fails for a chosen value that has no hash.
    pub fn adopt(&self, chosen: &BTreeSet<UnitKey>) -> Result<Record, Error> {
        let record = meros::adopt(&self.snapshot, &self.path, |key, _| {
            let key = convert::key_from_meros(key).ok()?;
            chosen.contains(&key).then_some(Policy::Enforce)
        })?;
        convert::record_from_meros(&record)
    }
}

/// The values a file holds in its `bytes` at the `asked` units, whether or not a package declares
/// some there; none when it is absent.
///
/// # Errors
///
/// Fails for bytes that cannot be read as the format.
pub fn held(
    format: DataFormat,
    bytes: Option<&[u8]>,
    asked: &BTreeSet<UnitPath>,
) -> Result<HeldValues, Error> {
    let Some(bytes) = bytes else {
        return Ok(HeldValues::default());
    };
    let mut values = Vec::new();
    for unit in asked {
        let schema = convert::schema_of(unit)?;
        for found in meros::units(convert::format(format), bytes, &schema)? {
            if let Current::Present(value) = found.current
                && found.key.as_str().parse::<UnitPath>()? == *unit
            {
                values.push((unit.clone(), convert::held_from_meros(value)));
                break;
            }
        }
    }
    Ok(values.into_iter().collect())
}
