//! The simple types every workflow shares: where a unit lives, and where its value comes from.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use meros::{Format, Identity, UnitKey};
use serde::{Deserialize, Serialize};

/// A file inside the project, by its path relative to the root, and the format meros edits it
/// in, when it is one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "PathBuf", into = "PathBuf")]
pub(crate) struct ProjectFile {
    path: PathBuf,
    format: Option<Format>,
}

/// Why a path names no project file.
#[derive(Debug)]
pub(crate) enum FileError {
    Outside(PathBuf),
    NoFormat(PathBuf),
}

impl ProjectFile {
    /// Parses a path relative to the project root.
    pub(crate) fn parse(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        let path = path.into();
        if !path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            return Err(FileError::Outside(path));
        }
        let format = match path.extension().and_then(|extension| extension.to_str()) {
            Some("toml") => Some(Format::Toml),
            Some("json" | "jsonc") => Some(Format::Json),
            Some("yaml" | "yml") => Some(Format::Yaml),
            _ => None,
        };
        Ok(Self { path, format })
    }

    /// The project file an absolute path below `root` names.
    pub(crate) fn within(root: &Path, file: &Path) -> Result<Self, FileError> {
        let relative = file
            .strip_prefix(root)
            .map_err(|_| FileError::Outside(file.to_owned()))?;
        Self::parse(relative)
    }

    /// The format values are written into the file in.
    pub(crate) fn format(&self) -> Result<Format, FileError> {
        self.format
            .ok_or_else(|| FileError::NoFormat(self.path.clone()))
    }

    /// Whether the file can hold comments: every format meros edits but strict JSON, which
    /// a `.json` file is read as.
    pub(crate) fn holds_comments(&self) -> bool {
        self.path
            .extension()
            .is_none_or(|extension| extension != "json")
    }

    /// The file's absolute path below `root`.
    pub(crate) fn under(&self, root: &Path) -> PathBuf {
        root.join(&self.path)
    }
}

impl PartialEq for ProjectFile {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

impl Eq for ProjectFile {}

impl PartialOrd for ProjectFile {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ProjectFile {
    fn cmp(&self, other: &Self) -> Ordering {
        self.path.cmp(&other.path)
    }
}

impl TryFrom<PathBuf> for ProjectFile {
    type Error = FileError;

    fn try_from(path: PathBuf) -> Result<Self, FileError> {
        Self::parse(path)
    }
}

impl From<ProjectFile> for PathBuf {
    fn from(file: ProjectFile) -> Self {
        file.path
    }
}

impl fmt::Display for ProjectFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.path.display().fmt(f)
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside(path) => write!(f, "{}: outside the project", path.display()),
            Self::NoFormat(path) => write!(
                f,
                "{}: gens writes values into TOML, JSON and YAML; any other file is written whole, as text",
                path.display()
            ),
        }
    }
}

impl Error for FileError {}

/// A unit's address in its file, as meros path text: keys, quoted where not bare, then the
/// selector meros adds for a list element, as in `a.b[="x"]`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct UnitPath(String);

/// An empty unit address.
#[derive(Debug)]
pub(crate) struct EmptyUnit;

impl UnitPath {
    /// The unit at a top-level key.
    pub(crate) fn top(key: &str) -> Self {
        let mut text = String::new();
        push_key(&mut text, key);
        Self(text)
    }

    /// The unit at `key` inside this one.
    pub(crate) fn child(&self, key: &str) -> Self {
        let mut text = self.0.clone();
        text.push('.');
        push_key(&mut text, key);
        Self(text)
    }

    /// The element of this list whose value is `literal`, a meros selector literal.
    pub(crate) fn element(&self, literal: &str) -> Self {
        Self(format!("{}[={literal}]", self.0))
    }

    /// The unit meros records under `key`.
    pub(crate) fn recorded(key: &UnitKey) -> Self {
        Self(key.as_str().to_owned())
    }

    /// The declared unit an address lies in: the address before its first selector.
    pub(crate) fn declared(&self) -> Self {
        Self(self.0[..self.0.find('[').unwrap_or(self.0.len())].to_owned())
    }

    /// Whether `other` is this unit or lies inside it.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        other
            .0
            .strip_prefix(&self.0)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.') || rest.starts_with('['))
    }

    /// Whether two units are the same or one lies inside the other.
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        self.covers(other) || other.covers(self)
    }

    pub(crate) fn to_meros(&self) -> Result<meros::Path, meros::PathError> {
        meros::Path::parse(&self.0)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The keys leading to the unit, unless it selects a list element.
    pub(crate) fn keys(&self) -> Option<Vec<String>> {
        let mut text = self.0.as_str();
        let mut keys = Vec::new();
        loop {
            if text.starts_with('"') {
                let mut stream = serde_json::Deserializer::from_str(text).into_iter::<String>();
                keys.push(stream.next()?.ok()?);
                text = &text[stream.byte_offset()..];
            } else {
                let end = text.find(['.', '[']).unwrap_or(text.len());
                keys.push(text[..end].to_owned());
                text = &text[end..];
            }
            match text.strip_prefix('.') {
                Some(rest) => text = rest,
                None if text.is_empty() => return Some(keys),
                None => return None,
            }
        }
    }
}

fn push_key(text: &mut String, key: &str) {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-');
    if bare {
        text.push_str(key);
    } else {
        text.push_str(&serde_json::Value::String(key.to_owned()).to_string());
    }
}

impl TryFrom<String> for UnitPath {
    type Error = EmptyUnit;

    fn try_from(text: String) -> Result<Self, EmptyUnit> {
        if text.is_empty() {
            Err(EmptyUnit)
        } else {
            Ok(Self(text))
        }
    }
}

impl From<UnitPath> for String {
    fn from(unit: UnitPath) -> Self {
        unit.0
    }
}

impl fmt::Display for UnitPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for EmptyUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a unit address is not empty")
    }
}

impl Error for EmptyUnit {}

/// How a declared table or list is owned: each member, or each element, on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Container {
    Members,
    Set,
}

impl Container {
    pub(crate) fn identity(self) -> Identity {
        match self {
            Self::Members => Identity::Members,
            Self::Set => Identity::Set,
        }
    }
}

/// Where a unit's value is defined: the package declaring it, and the Nickel path a project
/// overrides it at, such as `rust.lints.clippy.todo`, or for a value the package computes from one
/// of its paths, that path, `derived`: overriding it changes the value without setting it. Stored
/// as `package/path`, without the mark.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Origin {
    package: String,
    path: String,
    #[serde(skip)]
    derived: bool,
}

/// Where a unit's value comes from: where it is defined, the registry providing its package, and
/// who set the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lineage {
    pub(crate) origin: Origin,
    pub(crate) registry: Option<Provenance>,
    pub(crate) source: Source,
}

/// The registry a package comes from, and the commit it was pinned to; a registry read
/// from a directory has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Provenance {
    pub(crate) registry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) commit: Option<String>,
}

/// Who set a unit's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Source {
    /// The registry, as its entry for the package writes the value.
    #[default]
    Registry,
    /// The project's `gens.ncl`, overriding or extending the registry's entry.
    Project,
    /// Nobody gens can name: no registry entry provides the package.
    Unregistered,
}

/// Origin text without a `/` between package and path.
#[derive(Debug)]
pub(crate) struct MalformedOrigin(String);

impl Origin {
    pub(crate) fn new(package: &str, path: &str) -> Self {
        Self {
            package: package.to_owned(),
            path: path.to_owned(),
            derived: false,
        }
    }

    /// The origin of a value the package computes from the one at `path`.
    pub(crate) fn derived(package: &str, path: &str) -> Self {
        Self {
            derived: true,
            ..Self::new(package, path)
        }
    }

    /// Whether the package computes the value from the one at the path.
    pub(crate) fn is_derived(&self) -> bool {
        self.derived
    }

    pub(crate) fn package(&self) -> &str {
        &self.package
    }

    /// The origin of a value inside this one, `inner` its path there.
    pub(crate) fn within(&self, inner: Option<&str>) -> Self {
        match inner {
            Some(inner) => Self {
                path: format!("{}.{inner}", self.path),
                ..self.clone()
            },
            None => self.clone(),
        }
    }
}

impl Lineage {
    /// Whether `gens.ncl` can keep another value for the unit: a registry sets it, at a field of
    /// its package that an override in `gens.ncl` replaces, not computed in `outputs`, from that
    /// field or any other.
    pub(crate) fn keepable(&self) -> bool {
        self.source == Source::Registry
            && !self.origin.derived
            && self.origin.path.split('.').nth(1) != Some("outputs")
    }
}

/// A commit's abbreviated hash.
pub(crate) fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

impl TryFrom<String> for Origin {
    type Error = MalformedOrigin;

    fn try_from(text: String) -> Result<Self, MalformedOrigin> {
        match text.split_once('/') {
            Some((package, path)) => Ok(Self::new(package, path)),
            None => Err(MalformedOrigin(text)),
        }
    }
}

impl From<Origin> for String {
    fn from(origin: Origin) -> Self {
        format!("{}/{}", origin.package, origin.path)
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path)
    }
}

impl fmt::Display for Lineage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.origin)?;
        if let Some(registry) = &self.registry {
            write!(f, " @ {registry}")?;
        }
        f.write_str(match self.source {
            Source::Registry => "",
            Source::Project => ", set in gens.ncl",
            Source::Unregistered => ", from no registry entry",
        })
    }
}

impl fmt::Display for Provenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.registry)?;
        match &self.commit {
            Some(commit) => write!(f, " {}", short(commit)),
            None => Ok(()),
        }
    }
}

impl fmt::Display for MalformedOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: an origin is written package/path", self.0)
    }
}

impl Error for MalformedOrigin {}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(text: &str) -> UnitPath {
        UnitPath(text.to_owned())
    }

    #[test]
    fn unit_paths_quote_keys_that_are_not_bare() {
        let path = UnitPath::top("lint")
            .child("per-file-ignores")
            .child("test_*.py");
        assert_eq!(path.as_str(), r#"lint.per-file-ignores."test_*.py""#);
    }

    #[test]
    fn units_overlap_when_equal_or_nested() {
        assert!(unit("lints").overlaps(&unit("lints")));
        assert!(unit("lints.workspace").overlaps(&unit("lints")));
        assert!(unit("lints").overlaps(&unit("lints.workspace")));
        assert!(!unit("lints").overlaps(&unit("lints_extra")));
        assert!(!unit("workspace.lints").overlaps(&unit("lints")));
    }

    #[test]
    fn a_recorded_element_lies_in_its_declared_list() {
        assert_eq!(unit(r#"members[="a"]"#).declared(), unit("members"));
        assert_eq!(unit("lints.rust").declared(), unit("lints.rust"));
    }

    #[test]
    fn project_files_stay_inside_the_project_and_values_need_a_format() {
        assert!(ProjectFile::parse("crates/a/Cargo.toml").is_ok());
        assert!(matches!(
            ProjectFile::parse("../Cargo.toml"),
            Err(FileError::Outside(_))
        ));
        assert!(matches!(
            ProjectFile::parse("/etc/x.toml"),
            Err(FileError::Outside(_))
        ));
        assert!(matches!(
            ProjectFile::parse("README.md").map(|file| file.format()),
            Ok(Err(FileError::NoFormat(_)))
        ));
    }
}
