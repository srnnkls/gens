//! The directories a project's values are written in.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString as _};

use gens_registries::{CORE, Dir, FilePath, RegistryKey};

/// The directories a project's values are written in: the project's root, and each package
/// directory, a registry's, gens's core or a package gens generates, by its name.
#[derive(Debug, Clone)]
pub struct Places {
    /// The project's root.
    pub root: Dir,
    /// The package directories, by name.
    pub dirs: BTreeMap<String, Dir>,
}

impl Places {
    /// The places of a project at `root` that uses `registries`, and for which gens generates
    /// `packages`. Its core library is shown as `core`.
    pub fn new(
        root: Dir,
        registries: impl IntoIterator<Item = (RegistryKey, Dir)>,
        packages: impl IntoIterator<Item = (String, Dir)>,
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
    pub fn packaged(&self, file: &FilePath) -> bool {
        self.dirs.values().any(|dir| dir.contains(file))
    }

    /// A file as shown: the name of the package directory it lies in, none for the project's
    /// own, and its path below that directory.
    #[must_use]
    pub fn shown(&self, file: &FilePath) -> (Option<&str>, String) {
        let packaged = self
            .dirs
            .iter()
            .filter_map(|(name, dir)| Some((name.as_str(), file.below(dir)?)))
            .min_by_key(|(_, below)| below.split('/').count());
        if let Some((name, below)) = packaged {
            return (Some(name), below);
        }
        let own = file.below(&self.root);
        (None, own.unwrap_or_else(|| file.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{dir, source};

    #[test]
    fn a_file_is_shown_below_the_innermost_place_it_lies_in() {
        let registries = [("gens", "/store/gens"), ("loqui", "/project/loqui")];
        let places = Places::new(
            dir("/project"),
            registries.map(|(key, at)| (RegistryKey::from(key.to_owned()), dir(at))),
            [("host".to_owned(), dir("/store/gens/host"))],
        );
        for (file, name, below) in [
            ("/store/gens/main.ncl", Some("core"), "main.ncl"),
            ("/store/gens/host/main.ncl", Some("host"), "main.ncl"),
            ("/project/loqui/rust.ncl", Some("loqui"), "rust.ncl"),
            ("/project/own/rust.ncl", None, "own/rust.ncl"),
            ("/elsewhere/rust.ncl", None, "/elsewhere/rust.ncl"),
        ] {
            assert_eq!(places.shown(&source(file)), (name, below.to_owned()));
        }
    }
}
