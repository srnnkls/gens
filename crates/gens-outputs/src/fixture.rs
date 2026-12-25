//! What one package declares, for the tests.

use alloc::borrow::ToOwned as _;

use gens_registries::{Dir, FilePath};

use crate::declaration::Declaration;
use crate::file::ProjectFile;
use crate::origin::{Origin, Reach};
use crate::output::{Output, OutputFile, Policy, Text};
use crate::places::Places;

pub(crate) fn file(path: &str) -> ProjectFile {
    ProjectFile::parse(path).unwrap()
}

pub(crate) fn origin() -> Origin {
    Origin::new("rust".into(), "rust.lints".to_owned())
}

pub(crate) fn dir(path: &str) -> Dir {
    path.as_bytes().try_into().unwrap()
}

/// A file values are written in.
pub(crate) fn source(path: &str) -> FilePath {
    path.as_bytes().try_into().unwrap()
}

pub(crate) fn places() -> Places {
    Places::new(dir("/project"), [], [])
}

pub(crate) fn declaration<const N: usize>(files: [(&str, OutputFile); N]) -> Declaration {
    let output = Output {
        origin: origin(),
        reach: Reach::Direct,
        files: files.map(|(path, declared)| (file(path), declared)).into(),
    };
    Declaration::combine([output.claims(None)], places()).unwrap()
}

/// A file written whole.
pub(crate) fn text(body: &str, policy: Policy) -> OutputFile {
    OutputFile::Whole(Text {
        body: body.to_owned(),
        policy,
        defined: None,
        executable: false,
    })
}
