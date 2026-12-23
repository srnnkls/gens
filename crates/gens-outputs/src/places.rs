//! The directories a project's values are written in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The directories a project's values are written in: the project's root, and each package
/// directory, a registry's, gens's core or a package gens generates, by its name.
#[derive(Debug, Default, Clone)]
pub struct Places {
    /// The project's root.
    pub root: PathBuf,
    /// The package directories, by name.
    pub dirs: BTreeMap<String, PathBuf>,
}

impl Places {
    /// Whether a file lies in a package directory.
    #[must_use]
    pub fn packaged(&self, file: &Path) -> bool {
        self.dirs.values().any(|dir| file.starts_with(dir))
    }

    /// A file as shown: the name of the package directory it lies in, none for the project's
    /// own, and its path below that directory.
    #[must_use]
    pub fn shown(&self, file: &Path) -> (Option<&str>, String) {
        let packaged = self
            .dirs
            .iter()
            .filter_map(|(name, dir)| Some((name.as_str(), file.strip_prefix(dir).ok()?)))
            .min_by_key(|(_, below)| below.components().count());
        match packaged {
            Some((name, below)) => (Some(name), below.display().to_string()),
            None => match file.strip_prefix(&self.root) {
                Ok(below) => (None, below.display().to_string()),
                Err(_) => (None, file.display().to_string()),
            },
        }
    }
}
