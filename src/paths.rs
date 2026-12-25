//! Absolute paths, as gens's own types hold them and as the system takes them.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use gens_outputs::ProjectFile;
use gens_registries::{Dir, FilePath};

use crate::Result;

pub(crate) fn dir(path: &Path) -> Result<Dir> {
    Ok(path.as_os_str().as_bytes().try_into()?)
}

pub(crate) fn file(path: &Path) -> Result<FilePath> {
    Ok(path.as_os_str().as_bytes().try_into()?)
}

pub(crate) fn of_dir(dir: &Dir) -> &Path {
    Path::new(OsStr::from_bytes(dir.as_bytes()))
}

pub(crate) fn of_file(file: &FilePath) -> &Path {
    Path::new(OsStr::from_bytes(file.as_bytes()))
}

/// The path of a project's file.
pub(crate) fn under(root: &Path, file: &ProjectFile) -> PathBuf {
    root.join(file.as_str())
}

/// The file of the project at `root` that a path names, none for one that lies elsewhere or is no
/// text.
pub(crate) fn within(root: &Path, path: &Path) -> Option<ProjectFile> {
    let below = path.strip_prefix(root).ok()?.to_str()?;
    ProjectFile::parse(below).ok()
}
