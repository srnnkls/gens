//! A change of `gens.ncl`, which goes back when the sync after it fails.

use std::error::Error;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use gens_project::{Ending, Recorded};

use crate::Result;
use crate::sync;

/// A file gens changes, and the text it held before, none where there was no file.
pub(crate) struct Before {
    pub(crate) file: PathBuf,
    pub(crate) text: Option<String>,
}

impl Before {
    pub(crate) fn read(file: PathBuf) -> Result<Self> {
        let text = held(&file)?;
        Ok(Self { file, text })
    }

    fn put_back(self) -> Result<()> {
        match self.text {
            Some(text) => replace(&self.file, &text),
            None if self.file.exists() => Ok(fs::remove_file(fs::canonicalize(self.file)?)?),
            None => Ok(()),
        }
    }
}

/// Gives a file of the project's root a text.
pub(crate) fn replace(file: &Path, text: &str) -> Result<()> {
    gens_files::replace(file, text).map_err(|why| {
        let name = file.file_name().unwrap_or_default().display();
        format!("{name}: {why}").into()
    })
}

fn held(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display()).into()),
    }
}

/// The files as they were before the change.
pub(crate) struct Change {
    pub(crate) declaration: Before,
    /// `gens.lock`, where the change may pin a registry.
    pub(crate) lock: Option<Before>,
}

impl Change {
    /// Ends the change when a sync failed with `error`, and says how, where `finish` is the command
    /// that syncs it.
    pub(crate) fn failed(self, error: &(dyn Error + 'static), finish: &str) -> Result<String> {
        let Self { declaration, lock } = self;
        let recorded = if error.is::<sync::Recorded>() {
            Recorded::Values
        } else {
            Recorded::Nothing
        };
        let now = held(&declaration.file)?;
        let ending = Ending::of(recorded, declaration.text.as_deref(), now.as_deref());
        match ending {
            Ending::PutBack => {
                declaration.put_back()?;
                lock.map(Before::put_back).transpose()?;
            }
            Ending::Kept | Ending::Unchanged => {}
        }
        Ok(format!("{error}\n{}", ending.note(finish)))
    }
}
