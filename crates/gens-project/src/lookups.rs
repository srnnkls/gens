//! What packages look up in the project's files: `gens.files."go.mod"`, a file's text by its path;
//! `gens.glob."**/Cargo.toml"`, the texts of the files a pattern matches by their paths; and
//! `gens.paths."**/src/main.rs"`, those paths alone. Only the names Nickel sources write out are
//! known before anything is evaluated.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gens_registries::Inside;
use glob::{MatchOptions, Pattern};

/// The package serving `gens.files`.
pub const FILES: &str = "files";
/// The package serving `gens.glob`.
pub const GLOB: &str = "glob";
/// The package serving `gens.paths`.
pub const PATHS: &str = "paths";

/// The names Nickel sources look up, as they write them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LookupNames {
    /// The paths looked up in `gens.files`.
    pub files: BTreeSet<String>,
    /// The patterns looked up in `gens.glob`.
    pub texts: BTreeSet<String>,
    /// The patterns looked up in `gens.paths`.
    pub paths: BTreeSet<String>,
}

/// What is looked up inside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookups {
    files: BTreeSet<Inside>,
    texts: Vec<Pattern>,
    paths: Vec<Pattern>,
}

/// A name that finds nothing in a project.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadLookup {
    /// A path or pattern that leads out of the project.
    #[error("`{package}.\"{name}\"`: gens reads files inside the project only")]
    Outside {
        /// The package it is looked up in.
        package: &'static str,
        /// The name.
        name: String,
    },
    /// A pattern that cannot be read.
    #[error("`{package}.\"{pattern}\"`: {why}")]
    Malformed {
        /// The package it is looked up in.
        package: &'static str,
        /// The pattern.
        pattern: String,
        /// What is wrong with it.
        why: String,
    },
}

/// What the project's files hold of what was looked up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The text of each file by its path; one the project lacks is missing here.
    pub files: BTreeMap<String, String>,
    /// Per pattern of `gens.glob`, the texts of the files it matches, by path.
    pub texts: BTreeMap<String, BTreeMap<String, String>>,
    /// Per pattern of `gens.paths`, the paths it matches.
    pub paths: BTreeMap<String, BTreeSet<String>>,
}

impl TryFrom<LookupNames> for Lookups {
    type Error = BadLookup;

    fn try_from(
        LookupNames {
            files,
            texts,
            paths,
        }: LookupNames,
    ) -> Result<Self, BadLookup> {
        let files = files
            .into_iter()
            .map(|name| match Inside::try_from(name.clone()) {
                Ok(inside) => Ok(inside),
                Err(_) => Err(BadLookup::Outside {
                    package: FILES,
                    name,
                }),
            })
            .collect::<Result<_, _>>()?;
        let patterns = |package, patterns: BTreeSet<String>| {
            let patterns = patterns.into_iter();
            patterns
                .map(|written| pattern(package, written))
                .collect::<Result<_, _>>()
        };
        Ok(Self {
            files,
            texts: patterns(GLOB, texts)?,
            paths: patterns(PATHS, paths)?,
        })
    }
}

fn pattern(package: &'static str, pattern: String) -> Result<Pattern, BadLookup> {
    let leads_out = |step| step == "..";
    if pattern.starts_with('/') || pattern.split('/').any(leads_out) {
        return Err(BadLookup::Outside {
            package,
            name: pattern,
        });
    }
    Pattern::new(&pattern).map_err(|error| BadLookup::Malformed {
        package,
        pattern,
        why: error.to_string(),
    })
}

impl Lookups {
    /// The files looked up by path.
    pub fn files(&self) -> impl Iterator<Item = &Inside> {
        self.files.iter()
    }

    /// Whether any pattern is looked up, so that every file of the project counts.
    #[must_use]
    pub fn any_pattern(&self) -> bool {
        !(self.texts.is_empty() && self.paths.is_empty())
    }

    /// The patterns of `gens.glob` that match a path from the project's root.
    pub fn texts_at(&self, path: &Path) -> impl Iterator<Item = &str> {
        matching(&self.texts, path)
    }

    /// The patterns of `gens.paths` that match a path from the project's root.
    pub fn paths_at(&self, path: &Path) -> impl Iterator<Item = &str> {
        matching(&self.paths, path)
    }

    /// Nothing found yet, with a place for each pattern.
    #[must_use]
    pub fn nothing(&self) -> Found {
        let written = |pattern: &Pattern| pattern.as_str().to_owned();
        Found {
            files: BTreeMap::new(),
            texts: self
                .texts
                .iter()
                .map(|pattern| (written(pattern), BTreeMap::new()))
                .collect(),
            paths: self
                .paths
                .iter()
                .map(|pattern| (written(pattern), BTreeSet::new()))
                .collect(),
        }
    }

    /// The files whose text packages read: those looked up by path, present or not, and those
    /// `found` by a pattern of `gens.glob`.
    #[must_use]
    pub fn read(&self, found: &Found) -> BTreeSet<String> {
        self.files
            .iter()
            .map(Inside::to_string)
            .chain(found.texts.values().flat_map(BTreeMap::keys).cloned())
            .collect()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
        names.map(str::to_owned).into()
    }

    #[test]
    fn a_name_that_leads_out_of_the_project_finds_nothing() {
        let refused = |named: LookupNames| Lookups::try_from(named).unwrap_err().to_string();
        let files = |name| LookupNames {
            files: names([name]),
            ..LookupNames::default()
        };
        assert_eq!(
            refused(files("../go.mod")),
            "`files.\"../go.mod\"`: gens reads files inside the project only"
        );
        for pattern in ["/etc/*", "a/../*", ".."] {
            let texts = LookupNames {
                texts: names([pattern]),
                ..LookupNames::default()
            };
            assert_eq!(
                refused(texts),
                format!("`glob.\"{pattern}\"`: gens reads files inside the project only")
            );
        }
        let paths = LookupNames {
            paths: names(["a/***"]),
            ..LookupNames::default()
        };
        assert!(refused(paths).starts_with("`paths.\"a/***\"`: Pattern syntax error"));
    }

    #[test]
    fn a_star_stays_within_a_directory() {
        let lookups = Lookups::try_from(LookupNames {
            texts: names(["*/a.md", "**/a.md"]),
            paths: names(["a.*"]),
            ..LookupNames::default()
        })
        .unwrap();
        let texts = |path: &str| lookups.texts_at(Path::new(path)).collect::<Vec<_>>();
        assert_eq!(texts("a.md"), ["**/a.md"]);
        assert_eq!(texts("x/a.md"), ["**/a.md", "*/a.md"]);
        assert_eq!(texts("x/y/a.md"), ["**/a.md"]);
        let paths = |path: &str| lookups.paths_at(Path::new(path)).count();
        assert_eq!((paths("a.md"), paths("x/a.md")), (1, 0));
    }

    #[test]
    fn a_file_counts_as_read_by_its_path_even_when_absent() {
        let lookups = Lookups::try_from(LookupNames {
            files: names(["go.mod"]),
            texts: names(["*.md"]),
            paths: names(["*.rs"]),
        })
        .unwrap();
        let mut found = lookups.nothing();
        assert_eq!(lookups.read(&found), names(["go.mod"]));
        let held = |path: &str| (path.to_owned(), String::new());
        found.texts.insert("*.md".to_owned(), [held("a.md")].into());
        found.paths.insert("*.rs".to_owned(), names(["a.rs"]));
        assert_eq!(lookups.read(&found), names(["a.md", "go.mod"]));
    }
}
