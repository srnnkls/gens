//! What packages look up in the project's files: `gens.files."go.mod"`, a file's text by its path;
//! `gens.glob."**/Cargo.toml"`, the texts of the files a pattern matches by their paths; and
//! `gens.paths."**/src/main.rs"`, those paths alone. Only the names Nickel sources write out are
//! known before anything is evaluated.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;

use gens_registries::Inside;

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

/// A pattern for paths inside the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern(String);

/// A path or pattern that leads out of the project.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{package}.\"{name}\"`: gens reads files inside the project only")]
pub struct LeadsOut {
    package: &'static str,
    name: String,
}

/// What the project's files hold of what was looked up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The text of each file looked up by its path; none for one the project lacks.
    pub files: BTreeMap<String, Option<String>>,
    /// Per pattern of `gens.glob`, the texts of the files it matches, by path.
    pub texts: BTreeMap<String, BTreeMap<String, String>>,
    /// Per pattern of `gens.paths`, the paths it matches.
    pub paths: BTreeMap<String, BTreeSet<String>>,
}

/// The file a name of `gens.files` leads to.
///
/// # Errors
///
/// It leads out of the project.
pub fn file_inside(name: String) -> Result<Inside, LeadsOut> {
    let file = Inside::try_from(name);
    file.map_err(|outside| LeadsOut {
        package: FILES,
        name: outside.0,
    })
}

impl Pattern {
    /// The pattern a name of a package is.
    ///
    /// # Errors
    ///
    /// It leads out of the project.
    pub fn of(package: &'static str, name: String) -> Result<Self, LeadsOut> {
        let leads_out = |step| step == "..";
        if name.starts_with('/') || name.split('/').any(leads_out) {
            return Err(LeadsOut { package, name });
        }
        Ok(Self(name))
    }

    /// The pattern as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Found {
    /// The files whose text packages read: those looked up by path, present or not, and those a
    /// pattern of `gens.glob` matches.
    #[must_use]
    pub fn read(&self) -> BTreeSet<String> {
        let matched = self.texts.values().flat_map(BTreeMap::keys);
        self.files.keys().chain(matched).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::format;
    use alloc::string::{String, ToString as _};

    use super::*;

    #[test]
    fn a_name_that_leads_out_of_the_project_finds_nothing() {
        assert_eq!(
            file_inside("../go.mod".to_owned()).unwrap_err().to_string(),
            "`files.\"../go.mod\"`: gens reads files inside the project only"
        );
        for name in ["/etc/*", "a/../*", ".."] {
            assert_eq!(
                Pattern::of(GLOB, name.to_owned()).unwrap_err().to_string(),
                format!("`glob.\"{name}\"`: gens reads files inside the project only")
            );
        }
        for name in ["**/a.md", "a/..b/*", "a/./*"] {
            let pattern = Pattern::of(PATHS, name.to_owned()).unwrap();
            assert_eq!(pattern.as_str(), name);
        }
    }

    #[test]
    fn a_file_counts_as_read_by_its_path_even_when_absent() {
        let markdown = [("a.md".to_owned(), String::new())].into();
        let found = Found {
            files: [("go.mod".to_owned(), None)].into(),
            texts: [("*.md".to_owned(), markdown)].into(),
            paths: [("*.rs".to_owned(), ["a.rs".to_owned()].into())].into(),
        };
        assert_eq!(found.read(), ["a.md", "go.mod"].map(str::to_owned).into());
    }
}
