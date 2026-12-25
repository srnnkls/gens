//! Paths, for the tests.

use gens_registries::{Dir, FilePath};

pub(crate) fn dir(path: &str) -> Dir {
    path.as_bytes().try_into().unwrap()
}

pub(crate) fn source(path: &str) -> FilePath {
    path.as_bytes().try_into().unwrap()
}
