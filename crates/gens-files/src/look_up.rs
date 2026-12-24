//! Finds what packages look up in a project's files, and the Nickel files of a directory. A walk
//! over the project honours its ignore files, and stays out of nested repositories other than
//! declared submodules.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use gens_project::{Found, Lookups};
use ignore::{DirEntry, Walk, WalkBuilder};

/// Directories no walk enters: git's, and gens's own.
const UNWALKED: [&str; 2] = [".git", ".gens"];

/// Why the project's files could not be looked through.
#[derive(Debug, thiserror::Error)]
pub enum LookUpError {
    /// A file that cannot be read.
    #[error("{}: {why}", .file.display())]
    File {
        /// The file.
        file: PathBuf,
        /// What reading it gave.
        why: io::Error,
    },
    /// A directory that cannot be walked.
    #[error(transparent)]
    Walk(#[from] ignore::Error),
}

/// What the files of the project at `root` hold of what packages look up. One walk serves every
/// pattern, and reads only the files whose text one asks for.
///
/// # Errors
///
/// Fails for a file or a directory that cannot be read.
pub fn look_up(root: &Path, lookups: &Lookups) -> Result<Found, LookUpError> {
    let mut found = lookups.nothing();
    for name in lookups.files() {
        if let Some(text) = text(&root.join(name.as_str()))? {
            found.files.insert(name.to_string(), text);
        }
    }
    if !lookups.any_pattern() {
        return Ok(found);
    }
    for file in files(root) {
        let file = file?;
        let Ok(relative) = file.strip_prefix(root) else {
            continue;
        };
        let path = relative.to_string_lossy();
        for pattern in lookups.paths_at(relative) {
            let paths = found.paths.entry(pattern.to_owned()).or_default();
            paths.insert(path.clone().into_owned());
        }
        let mut patterns = lookups.texts_at(relative).peekable();
        if patterns.peek().is_none() {
            continue;
        }
        let Some(text) = text(&file)? else {
            continue;
        };
        for pattern in patterns {
            let texts = found.texts.entry(pattern.to_owned()).or_default();
            texts.insert(path.clone().into_owned(), text.clone());
        }
    }
    Ok(found)
}

/// Whether a string in one of the project's Nickel files ends in `name`, as an import of a file
/// so named does.
///
/// # Errors
///
/// Fails for a file or a directory that cannot be read.
pub fn nickel_names(root: &Path, name: &str) -> Result<bool, LookUpError> {
    let quoted = format!("{name}\"");
    for file in files(root) {
        let file = file?;
        if is_nickel(&file) && text(&file)?.is_some_and(|text| text.contains(&quoted)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The Nickel files under a directory, in order.
///
/// # Errors
///
/// Fails for a directory that cannot be read.
pub fn nickel_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if is_nickel(&path) {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn is_nickel(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("ncl"))
}

/// A file's text; nothing for a file that is absent or not text.
fn text(path: &Path) -> Result<Option<String>, LookUpError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
            Ok(None)
        }
        Err(why) => Err(LookUpError::File {
            file: path.to_owned(),
            why,
        }),
    }
}

/// The files a walk over the project comes by.
fn files(root: &Path) -> impl Iterator<Item = Result<PathBuf, ignore::Error>> {
    walk(root).filter_map(|entry| match entry {
        Ok(entry) if entry.file_type().is_some_and(|kind| kind.is_file()) => {
            Some(Ok(entry.into_path()))
        }
        Ok(_) => None,
        Err(error) => Some(Err(error)),
    })
}

fn walk(root: &Path) -> Walk {
    let top = root.to_owned();
    WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(move |entry| {
            !UNWALKED.iter().any(|name| entry.file_name() == *name) && !nested(&top, entry)
        })
        .build()
}

/// Whether `entry` is a repository below `root` other than a submodule.
fn nested(root: &Path, entry: &DirEntry) -> bool {
    entry.depth() > 0
        && entry.file_type().is_some_and(|kind| kind.is_dir())
        && entry.path().join(".git").exists()
        && !submodule(root, entry.path())
}

/// Whether `.gitmodules` of the repository holding `dir` declares it a submodule: the nearest
/// directory above it holding `.git`, or the project's root.
fn submodule(root: &Path, dir: &Path) -> bool {
    let Some(repository) = dir
        .ancestors()
        .skip(1)
        .find(|parent| *parent == root || parent.join(".git").exists())
    else {
        return false;
    };
    let (Ok(declared), Ok(relative)) = (
        fs::read_to_string(repository.join(".gitmodules")),
        dir.strip_prefix(repository),
    ) else {
        return false;
    };
    declared.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "path" && Path::new(value.trim().trim_matches('"')) == relative
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gens_project::LookupNames;

    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (path, text) in files {
            crate::replace(&root.join(path), text).unwrap();
        }
    }

    fn named<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
        names.map(str::to_owned).into()
    }

    #[test]
    fn a_walk_stays_out_of_what_is_ignored_and_of_other_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            &[
                (".gitignore", "built\n"),
                (".gitmodules", "[submodule \"own\"]\n\tpath = vendor/own\n"),
                ("a.md", "a"),
                ("built/a.md", ""),
                (".hidden/a.md", "h"),
                (".gens/a.md", ""),
                (".git/a.md", ""),
                ("other/.git/HEAD", ""),
                ("other/a.md", ""),
                ("vendor/own/.git", ""),
                ("vendor/own/a.md", "v"),
            ],
        );
        let lookups = LookupNames {
            texts: named(["**/a.md"]),
            ..LookupNames::default()
        };
        let found = look_up(root, &lookups.try_into().unwrap()).unwrap();
        let texts: Vec<(&str, &str)> = found.texts["**/a.md"]
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                (".hidden/a.md", "h"),
                ("a.md", "a"),
                ("vendor/own/a.md", "v")
            ]
        );
    }

    #[test]
    fn a_file_that_is_no_text_is_absent_by_name_and_pattern_and_still_has_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, &[("go.mod", "module a")]);
        fs::write(root.join("a.bin"), [0xff, 0xfe]).unwrap();
        let lookups = LookupNames {
            files: named(["go.mod", "a.bin", "gone"]),
            texts: named(["*.bin"]),
            paths: named(["*.bin", "*.rs"]),
        };
        let found = look_up(root, &lookups.try_into().unwrap()).unwrap();
        assert_eq!(found.files.into_keys().collect::<Vec<_>>(), ["go.mod"]);
        assert!(found.texts["*.bin"].is_empty());
        assert_eq!(found.paths["*.bin"], named(["a.bin"]));
        assert!(found.paths["*.rs"].is_empty());
    }

    #[test]
    fn a_name_counts_only_where_a_string_of_a_nickel_file_ends_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            &[
                ("a.txt", "\"gens.ncl\""),
                ("z.ncl", "gens.ncl \"gens.ncl.\""),
            ],
        );
        assert!(!nickel_names(root, "gens.ncl").unwrap());
        write(root, &[("in/b.ncl", "import \"../gens.ncl\"")]);
        assert!(nickel_names(root, "gens.ncl").unwrap());
        let ncl = ["in/b.ncl", "z.ncl"].map(|name| root.join(name));
        assert_eq!(nickel_files(root).unwrap(), ncl);
    }
}
