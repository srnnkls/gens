//! The simple types every workflow shares: where a unit lives, and where its value comes from.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use meros::{Format, Identity, Literal, Segment, UnitKey, Value};
use serde::{Deserialize, Serialize};

/// A file inside the project, by its path relative to the root, and the format meros edits it
/// in, when it is one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "PathBuf", into = "PathBuf")]
pub struct ProjectFile {
    path: PathBuf,
    format: Option<Format>,
}

/// Why a path names no project file.
#[derive(Debug)]
pub enum FileError {
    /// The path leads out of the project.
    Outside(PathBuf),
    /// gens writes no values into the file.
    NoFormat(PathBuf),
}

impl ProjectFile {
    /// Parses a path relative to the project root.
    ///
    /// # Errors
    ///
    /// Fails for a path that leads out of the project.
    pub fn parse(path: impl Into<PathBuf>) -> Result<Self, FileError> {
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
    ///
    /// # Errors
    ///
    /// Fails for a path that does not lie below `root`.
    pub fn within(root: &Path, file: &Path) -> Result<Self, FileError> {
        let relative = file
            .strip_prefix(root)
            .map_err(|_| FileError::Outside(file.to_owned()))?;
        Self::parse(relative)
    }

    /// The format values are written into the file in.
    ///
    /// # Errors
    ///
    /// Fails for a file gens writes no values into.
    pub fn format(&self) -> Result<Format, FileError> {
        self.format
            .ok_or_else(|| FileError::NoFormat(self.path.clone()))
    }

    /// Whether the file can hold comments: every format meros edits but strict JSON, which
    /// a `.json` file is read as.
    #[must_use]
    pub fn holds_comments(&self) -> bool {
        self.path
            .extension()
            .is_none_or(|extension| extension != "json")
    }

    /// The file's absolute path below `root`.
    #[must_use]
    pub fn under(&self, root: &Path) -> PathBuf {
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

/// The keys leading from a file's root to a value, at least one: where a declared value or its
/// container lies. Written as meros writes them, quoted where not bare, as in `a."b.c"`, and
/// ordered by that text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Keys(Vec<String>);

/// A unit's address in its file, written as meros writes a unit key and ordered by that text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum UnitPath {
    /// A unit an output declares.
    Declared(UnitSite),
    /// The element of the list at its keys that `literal`, canonical JSON, writes, as `a.b[="x"]`.
    Element {
        /// The list.
        list: Keys,
        /// The element.
        literal: String,
    },
}

/// Where a unit is declared: a value at its keys, as `a.b`, or a table of a keyed list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitSite {
    /// The value at its keys.
    Value(Keys),
    /// A table of a keyed list.
    Listed(Listed),
}

/// The table of a list whose field `by` holds `id`, as `a.b[name="x"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    list: Keys,
    by: String,
    id: Id,
}

/// What tells a table of a keyed list from the others.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Id {
    Text(String),
    Integer(i64),
    Boolean(bool),
}

/// Text that addresses no unit gens declares.
#[derive(Debug)]
pub struct MalformedUnit(String);

impl Keys {
    /// The top-level key.
    #[must_use]
    pub fn top(key: &str) -> Self {
        Self(vec![key.to_owned()])
    }

    /// `key` inside the value at these keys.
    #[must_use]
    pub fn child(&self, key: &str) -> Self {
        Self(self.0.iter().cloned().chain([key.to_owned()]).collect())
    }

    /// The keys of the table holding the value, unless that is the file's root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let (_, parent) = self.0.split_last()?;
        (!parent.is_empty()).then(|| Self(parent.to_vec()))
    }

    /// The element `literal` writes of the list at these keys.
    #[must_use]
    pub fn element(&self, literal: &str) -> UnitPath {
        UnitPath::Element {
            list: self.clone(),
            literal: literal.to_owned(),
        }
    }

    /// The table declared under `name` in the list here; one leaving out its field `by` gets it.
    ///
    /// # Errors
    ///
    /// Fails for a table whose field holds another name.
    pub fn listed(
        &self,
        by: &str,
        name: &str,
        table: &mut BTreeMap<String, Value>,
    ) -> Result<Listed, Misnamed> {
        let held = table
            .entry(by.to_owned())
            .or_insert_with(|| Value::String(name.to_owned()));
        Id::held(held)
            .filter(|id| id.to_string() == name)
            .map(|id| Listed {
                list: self.clone(),
                by: by.to_owned(),
                id,
            })
            .ok_or_else(|| Misnamed {
                by: by.to_owned(),
                name: name.to_owned(),
            })
    }

    /// The keys leading on from `outer`, as text; none where these do not lie below it.
    #[must_use]
    pub fn below(&self, outer: &Self) -> String {
        joined(self.0.strip_prefix(outer.0.as_slice()).unwrap_or_default())
    }

    /// The keys, outermost first.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// Whether `other` leads to the same value or to one inside it.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        other.0.starts_with(&self.0)
    }

    /// Whether two values are the same or one lies inside the other.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.covers(other) || other.covers(self)
    }

    /// The Nickel path these keys write below a record.
    #[must_use]
    pub fn nickel(&self) -> String {
        let bare = |key: &str| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
        };
        let names: Vec<String> = self
            .0
            .iter()
            .map(|key| match key {
                key if bare(key) => key.clone(),
                key => serde_json::Value::String(key.clone()).to_string(),
            })
            .collect();
        names.join(".")
    }

    /// The keys as a meros path.
    ///
    /// # Errors
    ///
    /// Fails for keys meros cannot read.
    pub fn to_meros(&self) -> Result<meros::Path, meros::PathError> {
        meros::Path::parse(&self.to_string())
    }
}

fn joined(keys: &[String]) -> String {
    let keys: Vec<String> = keys
        .iter()
        .map(|key| toml_edit::Key::new(key).display_repr().into_owned())
        .collect();
    keys.join(".")
}

impl Id {
    fn held(value: &Value) -> Option<Self> {
        match value {
            Value::String(text) => Some(Self::Text(text.clone())),
            Value::Integer(number) => Some(Self::Integer(*number)),
            Value::Boolean(boolean) => Some(Self::Boolean(*boolean)),
            Value::Map(_)
            | Value::List(_)
            | Value::BigInteger(_)
            | Value::Float(_)
            | Value::Datetime(_)
            | Value::Null => None,
        }
    }

    fn selected(literal: &Literal) -> Option<Self> {
        match literal {
            Literal::String(text) => Some(Self::Text(text.clone())),
            Literal::Integer(number) => Some(Self::Integer(*number)),
            Literal::Boolean(boolean) => Some(Self::Boolean(*boolean)),
            _ => None,
        }
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Integer(number) => write!(f, "{number}"),
            Self::Boolean(boolean) => write!(f, "{boolean}"),
        }
    }
}

impl Listed {
    /// What tells the table from the others, as `[name="x"]`.
    #[must_use]
    pub fn selector(&self) -> String {
        let id = match &self.id {
            Id::Text(text) => toml_edit::Value::from(text.as_str()),
            Id::Integer(number) => toml_edit::Value::from(*number),
            Id::Boolean(boolean) => toml_edit::Value::from(*boolean),
        };
        format!("[{}={id}]", Keys::top(&self.by))
    }

    /// Whether a table a file holds in the list is this one.
    #[must_use]
    pub fn names(&self, table: &serde_json::Value) -> bool {
        table.get(&self.by).is_some_and(|held| match &self.id {
            Id::Text(text) => held == text,
            Id::Integer(number) => held == number,
            Id::Boolean(boolean) => held == boolean,
        })
    }

    /// The table as a list holds it, without the field telling it apart.
    #[must_use]
    pub fn among(&self, list: serde_json::Value) -> Option<serde_json::Value> {
        let serde_json::Value::Array(tables) = list else {
            return None;
        };
        let mut table = tables.into_iter().find(|table| self.names(table))?;
        table.as_object_mut()?.remove(&self.by);
        Some(table)
    }
}

impl UnitSite {
    /// The keys of the value, or of the list holding the table.
    #[must_use]
    pub fn keys(&self) -> &Keys {
        match self {
            Self::Value(keys) | Self::Listed(Listed { list: keys, .. }) => keys,
        }
    }

    /// The keys the unit is declared at in Nickel, where a keyed list is a record.
    #[must_use]
    pub fn declared_at(&self) -> Keys {
        match self {
            Self::Value(keys) => keys.clone(),
            Self::Listed(listed) => listed.list.child(&listed.id.to_string()),
        }
    }

    /// Whether one file cannot hold both: equal, nested, or keying one list by two fields.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Listed(one), Self::Listed(other)) if one.list == other.list => {
                one.by != other.by || one.id == other.id
            }
            _ => self.keys().overlaps(other.keys()),
        }
    }
}

impl UnitPath {
    /// The keys of the unit's value or, for an element or a table, of its list.
    #[must_use]
    pub fn keys(&self) -> &Keys {
        match self {
            Self::Declared(site) => site.keys(),
            Self::Element { list, .. } => list,
        }
    }

    /// The identity its value, or the list holding it, has in a schema that addresses it.
    #[must_use]
    pub fn identity(&self) -> Identity {
        match self {
            Self::Declared(UnitSite::Value(_)) => Identity::Atomic,
            Self::Declared(UnitSite::Listed(listed)) => Identity::Keyed(listed.by.clone()),
            Self::Element { .. } => Identity::Set,
        }
    }

    /// Whether `other` is this unit or lies inside it.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        match self {
            Self::Declared(UnitSite::Value(keys)) => keys.covers(other.keys()),
            Self::Declared(UnitSite::Listed(_)) | Self::Element { .. } => self == other,
        }
    }

    fn from_segments(segments: &[Segment]) -> Option<Self> {
        let (keys, last) = match segments {
            [
                keys @ ..,
                last @ (Segment::Element(_) | Segment::Select { .. }),
            ] => (keys, Some(last)),
            keys => (keys, None),
        };
        let keys = keys
            .iter()
            .map(|segment| match segment {
                Segment::Key(key) => Some(key.clone()),
                Segment::Select { .. } | Segment::Any | Segment::Element(_) | _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .filter(|keys| !keys.is_empty())
            .map(Keys)?;
        Some(match last {
            Some(Segment::Element(literal)) => keys.element(literal),
            Some(Segment::Select { field, literal }) => UnitSite::from(Listed {
                list: keys,
                by: field.clone(),
                id: Id::selected(literal)?,
            })
            .into(),
            _ => keys.into(),
        })
    }
}

impl From<Keys> for UnitSite {
    fn from(keys: Keys) -> Self {
        Self::Value(keys)
    }
}

impl From<Listed> for UnitSite {
    fn from(listed: Listed) -> Self {
        Self::Listed(listed)
    }
}

impl From<UnitSite> for UnitPath {
    fn from(site: UnitSite) -> Self {
        Self::Declared(site)
    }
}

impl From<Keys> for UnitPath {
    fn from(keys: Keys) -> Self {
        UnitSite::from(keys).into()
    }
}

impl TryFrom<&UnitKey> for UnitPath {
    type Error = MalformedUnit;

    fn try_from(key: &UnitKey) -> Result<Self, MalformedUnit> {
        Self::from_segments(key.segments()).ok_or_else(|| MalformedUnit(key.as_str().to_owned()))
    }
}

impl FromStr for UnitPath {
    type Err = MalformedUnit;

    /// Reads a unit key, or keys written in any form TOML allows.
    fn from_str(text: &str) -> Result<Self, MalformedUnit> {
        let unit = match UnitKey::try_from(text.to_owned()) {
            Ok(key) => Self::from_segments(key.segments()),
            Err(_) => meros::Path::parse(text)
                .ok()
                .and_then(|path| Self::from_segments(path.segments())),
        };
        unit.ok_or_else(|| MalformedUnit(text.to_owned()))
    }
}

impl TryFrom<String> for UnitPath {
    type Error = MalformedUnit;

    fn try_from(text: String) -> Result<Self, MalformedUnit> {
        text.parse()
    }
}

impl TryFrom<String> for Keys {
    type Error = MalformedUnit;

    fn try_from(text: String) -> Result<Self, MalformedUnit> {
        match text.parse()? {
            UnitPath::Declared(UnitSite::Value(keys)) => Ok(keys),
            UnitPath::Declared(UnitSite::Listed(_)) | UnitPath::Element { .. } => {
                Err(MalformedUnit(text))
            }
        }
    }
}

impl From<Keys> for String {
    fn from(keys: Keys) -> Self {
        keys.to_string()
    }
}

impl From<UnitPath> for String {
    fn from(unit: UnitPath) -> Self {
        unit.to_string()
    }
}

impl PartialOrd for Keys {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Keys {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl PartialOrd for UnitSite {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for UnitSite {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl PartialOrd for UnitPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for UnitPath {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&joined(&self.0))
    }
}

impl fmt::Display for UnitSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(keys) => write!(f, "{keys}"),
            Self::Listed(listed) => write!(f, "{}{}", listed.list, listed.selector()),
        }
    }
}

impl fmt::Display for UnitPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declared(site) => write!(f, "{site}"),
            Self::Element { list, literal } => write!(f, "{list}[={literal}]"),
        }
    }
}

impl fmt::Display for MalformedUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: a value's address is written `a.b`, a list element's `a.b[=\"x\"]`, a table's in \
             a keyed list `a.b[name=\"x\"]`",
            self.0
        )
    }
}

impl Error for MalformedUnit {}

/// A table declared under one key of a keyed list whose own field holds another.
#[derive(Debug)]
pub struct Misnamed {
    by: String,
    name: String,
}

impl fmt::Display for Misnamed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the table is declared as {:?}, but its own field {} holds another; leave the field out",
            self.name, self.by
        )
    }
}

impl Error for Misnamed {}

/// How a declared table or list is owned: each member, or each element, on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    /// A table, owned member by member.
    Members,
    /// A list, owned element by element.
    Set,
    /// A list of tables, each told from the others by the named field.
    Keyed(String),
}

impl Container {
    /// The identity meros gives what lies in it.
    #[must_use]
    pub fn identity(self) -> Identity {
        match self {
            Self::Members => Identity::Members,
            Self::Set => Identity::Set,
            Self::Keyed(by) => Identity::Keyed(by),
        }
    }
}

/// Where a unit's value is defined: the package declaring it, and the Nickel path a project
/// overrides it at, such as `rust.lints.clippy.todo`, or for a value the package computes from one
/// of its paths, that path, `derived`: overriding it changes the value without setting it. Stored
/// as `package/path`, without the mark.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Origin {
    package: String,
    path: String,
    #[serde(skip)]
    derived: bool,
}

/// Where a unit's value comes from: where it is defined, the registry providing its package, and
/// who set the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    /// Where it is defined.
    pub origin: Origin,
    /// The registry providing the package.
    pub registry: Option<Provenance>,
    /// Who set the value.
    pub source: Source,
}

/// The registry a package comes from, and the commit it was pinned to; a registry read
/// from a directory has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// The registry's name in `gens.ncl`.
    pub registry: String,
    /// The commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// Who set a unit's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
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
pub struct MalformedOrigin(String);

impl Origin {
    /// The origin of the value at `path`.
    #[must_use]
    pub fn new(package: &str, path: &str) -> Self {
        Self {
            package: package.to_owned(),
            path: path.to_owned(),
            derived: false,
        }
    }

    /// The origin of a value the package computes from the one at `path`.
    #[must_use]
    pub fn derived(package: &str, path: &str) -> Self {
        Self {
            derived: true,
            ..Self::new(package, path)
        }
    }

    /// Whether the package computes the value from the one at the path.
    #[must_use]
    pub fn is_derived(&self) -> bool {
        self.derived
    }

    /// The package declaring the value.
    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    /// The origin of a value inside this one, `inner` its path there.
    #[must_use]
    pub fn within(&self, inner: Option<&Keys>) -> Self {
        match inner {
            Some(inner) => Self {
                path: format!("{}.{}", self.path, inner.nickel()),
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
    #[must_use]
    pub fn keepable(&self) -> bool {
        self.source == Source::Registry
            && !self.origin.derived
            && self.origin.path.split('.').nth(1) != Some("outputs")
    }
}

/// A commit's abbreviated hash.
#[must_use]
pub fn short(commit: &str) -> &str {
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

    type TestResult = Result<(), Box<dyn Error>>;

    fn keys(names: &[&str]) -> Keys {
        Keys(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn an_address_reads_back_as_written_whatever_its_keys_hold() -> TestResult {
        let list = keys(&["lint", "per-file-ignores"]);
        for (key, text) in [
            ("plain", "lint.per-file-ignores.plain"),
            ("test_*.py", r#"lint.per-file-ignores."test_*.py""#),
            ("tests/[ab].py", r#"lint.per-file-ignores."tests/[ab].py""#),
            (r#"[="x"]"#, r#"lint.per-file-ignores.'[="x"]'"#),
            (r"back\slash", r"lint.per-file-ignores.'back\slash'"),
            ("", r#"lint.per-file-ignores."""#),
        ] {
            let value = UnitPath::from(list.child(key));
            let element = list.child(key).element(r#""a.b]""#);
            assert_eq!(value.to_string(), text);
            assert_eq!(text.parse::<UnitPath>()?, value);
            assert_eq!(element.to_string().parse::<UnitPath>()?, element);
            assert_eq!(
                UnitPath::try_from(&UnitKey::try_from(element.to_string())?)?,
                element
            );
        }
        Ok(())
    }

    #[test]
    fn an_address_quoted_another_way_is_the_same() -> TestResult {
        let unit = UnitPath::from(keys(&["a", r#"b"c"#]));
        assert_eq!(r#"a."b\"c""#.parse::<UnitPath>()?, unit);
        assert_eq!(r#""a".'b"c'"#.parse::<UnitPath>()?, unit);
        Ok(())
    }

    #[test]
    fn text_addressing_no_unit_is_refused() {
        for text in ["", "a.", "a..b", "a[]", "a[0]", "a[id=x]", r#"[="x"]"#] {
            assert!(text.parse::<UnitPath>().is_err(), "{text}");
        }
        assert!(Keys::try_from(r#"a[="x"]"#.to_owned()).is_err());
        assert!(Keys::try_from(r#"a[id="x"]"#.to_owned()).is_err());
    }

    fn site(text: &str) -> Result<UnitSite, Box<dyn Error>> {
        match text.parse()? {
            UnitPath::Declared(site) => Ok(site),
            UnitPath::Element { .. } => Err(text.into()),
        }
    }

    #[test]
    fn a_table_of_a_keyed_list_reads_back_as_meros_writes_it() -> TestResult {
        for text in [
            r#"bans.deny[crate="redb"]"#,
            r#"a."b.c"["the id"="x]"]"#,
            r#"a[id='say "hi"']"#,
            "ports[port=8080]",
            "flags[on=true]",
        ] {
            let table = site(text)?;
            assert!(matches!(table, UnitSite::Listed(_)), "{text}");
            assert_eq!(table.to_string(), text);
            assert_eq!(
                UnitPath::try_from(&UnitKey::try_from(text.to_owned())?)?,
                table.into()
            );
        }
        Ok(())
    }

    #[test]
    fn a_table_is_identified_by_its_key_unless_its_own_field_disagrees() -> TestResult {
        let list = keys(&["deny"]);
        let mut unnamed = BTreeMap::new();
        let table = UnitSite::from(list.listed("crate", "redb", &mut unnamed)?);
        assert_eq!(table.to_string(), r#"deny[crate="redb"]"#);
        assert_eq!(unnamed["crate"], Value::String("redb".to_owned()));

        let mut numbered = BTreeMap::from([("port".to_owned(), Value::Integer(8080))]);
        let table = UnitSite::from(list.listed("port", "8080", &mut numbered)?);
        assert_eq!(table.to_string(), "deny[port=8080]");
        assert_eq!(table.declared_at(), list.child("8080"));

        for held in [Value::String("regex".to_owned()), Value::List(Vec::new())] {
            let mut other = BTreeMap::from([("crate".to_owned(), held)]);
            assert!(list.listed("crate", "redb", &mut other).is_err());
        }
        Ok(())
    }

    #[test]
    fn tables_of_one_list_overlap_when_the_same_or_keyed_by_other_fields() -> TestResult {
        let redb = site(r#"bans.deny[crate="redb"]"#)?;
        for (other, overlaps) in [
            (r#"bans.deny[crate="redb"]"#, true),
            (r#"bans.deny[crate="regex"]"#, false),
            (r#"bans.deny[name="regex"]"#, true),
            (r#"bans.skip[crate="redb"]"#, false),
            ("bans", true),
            ("bans.deny", true),
            ("bans.deny.redb", true),
            ("bans.skip", false),
        ] {
            assert_eq!(redb.overlaps(&site(other)?), overlaps, "{other}");
            assert_eq!(site(other)?.overlaps(&redb), overlaps, "{other}");
        }
        Ok(())
    }

    #[test]
    fn values_overlap_when_equal_or_nested() {
        let lints = keys(&["lints"]);
        assert!(lints.overlaps(&lints));
        assert!(lints.child("workspace").overlaps(&lints));
        assert!(lints.overlaps(&lints.child("workspace")));
        assert!(!lints.overlaps(&keys(&["lints_extra"])));
        assert!(!keys(&["workspace", "lints"]).overlaps(&lints));
    }

    #[test]
    fn a_list_covers_its_elements_and_an_element_only_itself() {
        let members = keys(&["members"]);
        let element = members.element(r#""a""#);
        assert_eq!(element.keys(), &members);
        assert!(UnitPath::from(members.clone()).covers(&element));
        assert!(element.covers(&element));
        assert!(!element.covers(&members.clone().into()));
        assert!(!element.covers(&members.element(r#""b""#)));
    }

    #[test]
    fn a_nickel_path_quotes_only_keys_that_are_not_bare() {
        assert_eq!(
            keys(&["pedantic", "priority", r#"say "hi""#]).nickel(),
            r#"pedantic.priority."say \"hi\"""#
        );
    }

    #[test]
    fn addresses_order_by_their_text() {
        let mut ordered = [keys(&["a", "b"]), keys(&["a-b"]), keys(&["a", "b c"])];
        ordered.sort();
        assert_eq!(
            ordered.map(|keys| keys.to_string()),
            ["a-b", r#"a."b c""#, "a.b"]
        );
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
