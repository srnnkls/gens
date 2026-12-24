//! A change of `gens.ncl`, which goes back when the sync after it fails.

use std::error::Error;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use gens_project::{Ending, Recorded};

use crate::Result;
use crate::sync;

/// A file gens changes, and the text it held before, none where there was no file.
pub(crate) struct Before<'r> {
    pub(crate) root: &'r Path,
    pub(crate) name: &'static str,
    pub(crate) text: Option<String>,
}

impl<'r> Before<'r> {
    pub(crate) fn read(root: &'r Path, name: &'static str) -> Result<Self> {
        let text = held(&root.join(name))?;
        Ok(Self { root, name, text })
    }

    fn put_back(self) -> Result<()> {
        let Self { root, name, text } = self;
        let file = root.join(name);
        match text {
            Some(text) => replace(root, name, &text),
            None if file.exists() => Ok(fs::remove_file(fs::canonicalize(file)?)?),
            None => Ok(()),
        }
    }
}

/// Gives the file `name` of the project at `root` a text.
pub(crate) fn replace(root: &Path, name: &str, text: &str) -> Result<()> {
    gens_files::replace(&root.join(name), text).map_err(|why| format!("{name}: {why}").into())
}

fn held(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display()).into()),
    }
}

/// The files as they were before the change.
pub(crate) struct Change<'r> {
    pub(crate) declaration: Before<'r>,
    /// `gens.lock`, where the change may pin a registry.
    pub(crate) lock: Option<Before<'r>>,
}

impl Change<'_> {
    /// Ends the change when a sync failed with `error`, and says how, where `finish` is the command
    /// that syncs it.
    pub(crate) fn failed(self, error: &(dyn Error + 'static), finish: &str) -> Result<String> {
        let Self { declaration, lock } = self;
        let recorded = if error.is::<sync::Recorded>() {
            Recorded::Values
        } else {
            Recorded::Nothing
        };
        let now = held(&declaration.root.join(declaration.name))?;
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
