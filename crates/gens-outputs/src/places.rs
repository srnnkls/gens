//! The directories a project's values are written in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gens_registries::{CORE, RegistryKey};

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
    /// The places of a project at `root` that uses `registries`, and for which gens generates
    /// `packages`. Its core library is shown as `core`.
    pub fn new(
        root: PathBuf,
        registries: impl IntoIterator<Item = (RegistryKey, PathBuf)>,
        packages: impl IntoIterator<Item = (String, PathBuf)>,
    ) -> Self {
        let registries = registries.into_iter().map(|(key, dir)| {
            let name = if key.as_str() == CORE {
                "core".to_owned()
            } else {
                key.to_string()
            };
            (name, dir)
        });
        Self {
            root,
            dirs: registries.chain(packages).collect(),
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_shown_below_the_innermost_place_it_lies_in() {
        let registries = [("gens", "/store/gens"), ("loqui", "/project/loqui")];
        let places = Places::new(
            "/project".into(),
            registries.map(|(key, dir)| (RegistryKey::from(key.to_owned()), dir.into())),
            [("host".to_owned(), "/store/gens/host".into())],
        );
        for (file, name, below) in [
            ("/store/gens/main.ncl", Some("core"), "main.ncl"),
            ("/store/gens/host/main.ncl", Some("host"), "main.ncl"),
            ("/project/loqui/rust.ncl", Some("loqui"), "rust.ncl"),
            ("/project/own/rust.ncl", None, "own/rust.ncl"),
            ("/elsewhere/rust.ncl", None, "/elsewhere/rust.ncl"),
        ] {
            assert_eq!(places.shown(Path::new(file)), (name, below.to_owned()));
        }
    }
}
