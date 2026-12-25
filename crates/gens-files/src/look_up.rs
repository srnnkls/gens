//! Finds what packages look up in a project's files, and the Nickel files of a directory. A walk
//! over the project honours its ignore files, and stays out of nested repositories other than
//! declared submodules.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use gens_project::{Found, GLOB, LeadsOut, LookupNames, PATHS};
use gens_registries::Inside;
use glob::{MatchOptions, Pattern};
use ignore::{DirEntry, Walk, WalkBuilder};

/// Directories no walk enters: git's, and gens's own.
const UNWALKED: [&str; 2] = [".git", ".gens"];

/// Why the project's files could not be looked through.
#[derive(Debug, thiserror::Error)]
pub enum LookUpError {
    /// A path or pattern that leads out of the project.
    #[error(transparent)]
    Outside(#[from] LeadsOut),
    /// A pattern that cannot be read.
    #[error("`{package}.\"{pattern}\"`: {why}")]
    Malformed {
        /// The package it is looked up in.
        package: &'static str,
        /// The pattern.
        pattern: String,
        /// What is wrong with it.
        why: glob::PatternError,
    },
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

/// What is looked up inside a project.
struct Lookups {
    files: BTreeSet<Inside>,
    texts: Vec<Pattern>,
    paths: Vec<Pattern>,
}

impl TryFrom<LookupNames> for Lookups {
    type Error = LookUpError;

    fn try_from(names: LookupNames) -> Result<Self, LookUpError> {
        let files = names.files.into_iter().map(gens_project::file_inside);
        let patterns = |package, names: BTreeSet<String>| {
            let patterns = names.into_iter().map(|name| pattern(package, name));
            patterns.collect::<Result<_, _>>()
        };
        Ok(Self {
            files: files.collect::<Result<_, _>>()?,
            texts: patterns(GLOB, names.texts)?,
            paths: patterns(PATHS, names.paths)?,
        })
    }
}

fn pattern(package: &'static str, name: String) -> Result<Pattern, LookUpError> {
    let pattern = gens_project::Pattern::of(package, name)?;
    Pattern::new(pattern.as_str()).map_err(|why| LookUpError::Malformed {
        package,
        pattern: pattern.as_str().to_owned(),
        why,
    })
}

/// `*` stays within one directory, `**` leads through any.
fn matching<'p>(patterns: &'p [Pattern], path: &Path) -> impl Iterator<Item = &'p str> {
    let options = MatchOptions {
        require_literal_separator: true,
        ..MatchOptions::new()
    };
    patterns
        .iter()
        .filter(move |pattern| pattern.matches_path_with(path, options))
        .map(Pattern::as_str)
}

fn places<T: Default>(patterns: &[Pattern]) -> BTreeMap<String, T> {
    let patterns = patterns.iter();
    patterns
        .map(|pattern| (pattern.as_str().to_owned(), T::default()))
        .collect()
}

/// What the files of the project at `root` hold of the names packages look up. One walk serves
/// every pattern, and reads only the files whose text one asks for.
///
/// # Errors
///
/// Fails for a name that leads out of the project, a pattern that cannot be read, and a file or a
/// directory that cannot be read.
pub fn look_up(root: &Path, names: LookupNames) -> Result<Found, LookUpError> {
    let lookups = Lookups::try_from(names)?;
    let mut found = Found {
        files: BTreeMap::new(),
        texts: places(&lookups.texts),
        paths: places(&lookups.paths),
    };
    for name in &lookups.files {
        let text = text(&root.join(name.as_str()))?;
        found.files.insert(name.to_string(), text);
    }
    if lookups.texts.is_empty() && lookups.paths.is_empty() {
        return Ok(found);
    }
    for file in files(root) {
        let file = file?;
        let Ok(relative) = file.strip_prefix(root) else {
            continue;
        };
        let path = relative.to_string_lossy();
        for pattern in matching(&lookups.paths, relative) {
            let paths = found.paths.entry(pattern.to_owned()).or_default();
            paths.insert(path.clone().into_owned());
        }
        let mut patterns = matching(&lookups.texts, relative).peekable();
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
        let found = look_up(root, lookups).unwrap();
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
        let found = look_up(root, lookups).unwrap();
        let held = |name: &str| found.files[name].as_deref();
        assert_eq!(held("go.mod"), Some("module a"));
        assert_eq!((held("a.bin"), held("gone")), (None, None));
        assert!(found.texts["*.bin"].is_empty());
        assert_eq!(found.paths["*.bin"], named(["a.bin"]));
        assert!(found.paths["*.rs"].is_empty());
    }

    #[test]
    fn the_project_is_walked_only_for_a_pattern() {
        let dir = tempfile::tempdir().unwrap();
        let unwalkable = dir.path().join("gone");
        let by_name = LookupNames {
            files: named(["go.mod"]),
            ..LookupNames::default()
        };
        let found = look_up(&unwalkable, by_name).unwrap();
        assert_eq!(found.files["go.mod"], None);
        let by_pattern = LookupNames {
            paths: named(["*.mod"]),
            ..LookupNames::default()
        };
        assert!(look_up(&unwalkable, by_pattern).is_err());
    }

    #[test]
    fn a_star_stays_within_a_directory() {
        let texts = ["*/a.md", "**/a.md"].map(|text| Pattern::new(text).unwrap());
        let at = |path: &str| matching(&texts, Path::new(path)).collect::<Vec<_>>();
        assert_eq!(at("a.md"), ["**/a.md"]);
        assert_eq!(at("x/a.md"), ["*/a.md", "**/a.md"]);
        assert_eq!(at("x/y/a.md"), ["**/a.md"]);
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
