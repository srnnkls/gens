//! A project's files: read, planned together, and written.

use std::path::{Path, PathBuf};

use gens_outputs::{Carried, DataFormat, Planned, ProjectFile, Stop, Target};
use meros::{AppliedTarget, ApplyError, Force, Snapshot};

use crate::convert;
use crate::error::Error;

/// The files of some targets as the project holds them.
#[derive(Debug)]
pub struct Read {
    root: PathBuf,
    files: Vec<(ProjectFile, DataFormat)>,
    snapshot: Snapshot,
}

/// What to write into them.
#[derive(Debug)]
pub struct Plan {
    root: PathBuf,
    files: Vec<(ProjectFile, DataFormat)>,
    edits: meros::Plan,
}

impl Read {
    /// Reads the files of the `targets` in the project at `root`.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be read, or not as its format, for two targets that are one
    /// file, and for values the format cannot hold.
    pub fn files(root: &Path, targets: &[Target]) -> Result<Self, Error> {
        let files = targets
            .iter()
            .map(|target| (target.file.clone(), target.format));
        let read = targets.iter();
        let read = read.map(|target| convert::target_to_meros(root, target));
        Ok(Self {
            root: root.to_owned(),
            files: files.collect(),
            snapshot: meros::read(read.collect::<Result<_, _>>()?)?,
        })
    }

    /// Plans the values of every file.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be edited.
    pub fn plan(self) -> Result<Plan, Error> {
        Ok(Plan {
            edits: meros::plan(&self.snapshot, &Force::Off)?,
            root: self.root,
            files: self.files,
        })
    }
}

impl Plan {
    /// The plan of each file.
    ///
    /// # Errors
    ///
    /// Fails for a value where gens writes none.
    pub fn planned(&self) -> Result<Vec<Planned>, Error> {
        let planned = self.files.iter().zip(self.edits.targets());
        planned
            .map(|((file, format), planned)| convert::planned_from_meros(file, *format, planned))
            .collect()
    }

    /// Writes the files, up to the first that changed since it was read or that cannot be
    /// written.
    ///
    /// # Errors
    ///
    /// Fails for a plan with a conflict in it, with nothing written.
    pub fn apply(self) -> Result<Carried, Error> {
        let within = |file: &Path| {
            let below = file.strip_prefix(&self.root).unwrap_or(file);
            ProjectFile::parse(below.to_string_lossy())
        };
        let (settled, stopped) = match meros::apply(self.edits) {
            Ok(applied) => (applied.targets, None),
            Err(ApplyError::Io {
                file,
                source,
                settled,
            }) => (settled, Some(Stop::at(within(&file)?, &source))),
            Err(ApplyError::Changed { file, settled }) => {
                (settled, Some(Stop::changed(within(&file)?)))
            }
            Err(
                refused @ (ApplyError::InMemory { .. }
                | ApplyError::Conflicted { .. }
                | ApplyError::Unverified { .. }),
            ) => return Err(Error::Refused(refused)),
        };
        let values = settled.iter().map(|AppliedTarget { file, record, .. }| {
            Ok((within(file)?, convert::record_from_meros(record)?))
        });
        Ok(Carried {
            values: values.collect::<Result<_, Error>>()?,
            texts: Vec::new(),
            stopped,
        })
    }
}
