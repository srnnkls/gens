//! `.gens/state.ncl`: what gens last wrote, kept between runs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gens_outputs::{
    Acquired, Container, DataFormat, FileError, Kept, MalformedOrigin, MalformedUnit, NoFormat,
    NotAHash, Origin, ProjectFile, Provenance, Source, State, UnitPath, Whence, Written,
    WrittenText, WrittenUnit, WrittenValues,
};
use gens_registries::{NotACommit, RegistryName};
use meros::{Entry, Record, UnitKey, UnitKeyError};
use serde::{Deserialize, Serialize, ser};

use crate::data::{self, Printed, Unreadable};

/// The file what gens last wrote is kept in, below the project's root.
pub const STATE: &str = ".gens/state.ncl";
const HEADER: &str =
    "Written by gens sync: what it wrote into each file, and where each value came from.";

type Result<T, E = BadRecord> = std::result::Result<T, E>;

/// Why a project's `.gens/state.ncl` cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// It holds other data than gens writes.
    #[error(transparent)]
    Unreadable(#[from] Unreadable),
    /// It names something else than a file of the project.
    #[error("{STATE}: {0}")]
    File(#[from] FileError),
    /// What it records of a file is nothing gens writes.
    #[error("{STATE}: {file}: {why}")]
    Record {
        /// The file.
        file: ProjectFile,
        /// What is wrong with its record.
        why: BadRecord,
    },
}

/// A record of a file gens does not write.
#[derive(Debug, thiserror::Error)]
pub enum BadRecord {
    /// It holds a text and values.
    #[error("recorded both as a file written whole and by its values")]
    Twofold,
    /// It holds a text gens keeps for more than one reason.
    #[error("a file written whole is one of seeded, adopted and merged")]
    KeptTwice,
    /// It names no package output.
    #[error(transparent)]
    Origin(#[from] MalformedOrigin),
    /// It names no value of a file.
    #[error(transparent)]
    Unit(#[from] MalformedUnit),
    /// It holds no hash of a text.
    #[error(transparent)]
    Hash(#[from] NotAHash),
    /// It names no commit of a registry.
    #[error(transparent)]
    Commit(#[from] NotACommit),
    /// It holds values of a file whose format gens does not write.
    #[error(transparent)]
    Format(#[from] NoFormat),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct FileRecord {
    #[serde(skip_serializing_if = "unrecorded")]
    record: Record,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    origins: BTreeMap<String, String>,
    /// By package.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    registries: BTreeMap<String, ProvenanceRecord>,
    /// Absent for a unit the registry set.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    sources: BTreeMap<String, SourceRecord>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    containers: BTreeMap<String, ContainerRecord>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    adopted: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<TextRecord>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    created: bool,
}

#[derive(Serialize, Deserialize)]
struct TextRecord {
    hash: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    seeded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    adopted: bool,
    /// The lines of the text the project's edits were last merged with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merged: Option<Vec<String>>,
    origin: String,
    #[serde(default)]
    source: SourceRecord,
}

#[derive(Serialize, Deserialize)]
struct ProvenanceRecord {
    registry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    commit: Option<String>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SourceRecord {
    #[default]
    Registry,
    Project,
    Unregistered,
}

#[derive(Serialize, Deserialize)]
enum ContainerRecord {
    Members,
    Set,
    Keyed(String),
}

fn unrecorded(record: &Record) -> bool {
    record.entries.is_empty()
}

impl FileRecord {
    fn parse(self, file: &ProjectFile) -> Result<Written> {
        match self {
            Self {
                record,
                origins,
                mut registries,
                sources: _,
                containers,
                adopted: _,
                text: Some(text),
                created: false,
            } if unrecorded(&record) && origins.is_empty() && containers.is_empty() => {
                let origin: Origin = text.origin.parse()?;
                Ok(Written::Whole(WrittenText {
                    registry: registries
                        .remove(origin.package().as_str())
                        .map(ProvenanceRecord::parse)
                        .transpose()?,
                    source: text.source.into(),
                    origin,
                    kept: text.kept()?,
                }))
            }
            Self { text: Some(_), .. } => Err(BadRecord::Twofold),
            Self {
                record,
                origins,
                registries,
                sources,
                containers,
                adopted,
                text: None,
                created,
            } => {
                let format = DataFormat::of(file)?;
                let (units, unaddressed) = units(record.entries, origins, &sources, &adopted)?;
                Ok(Written::Values(WrittenValues {
                    format,
                    units,
                    unaddressed,
                    comments: record.comments,
                    made: record.containers,
                    registries: registries
                        .into_iter()
                        .map(|(package, registry)| Ok((package.into(), registry.parse()?)))
                        .collect::<Result<_>>()?,
                    containers: containers
                        .into_iter()
                        .map(|(list, container)| Ok((list.try_into()?, container.into())))
                        .collect::<Result<_>>()?,
                    created,
                }))
            }
        }
    }
}

/// The units meros recorded, each with its own origin or that of a value around it, and what it
/// recorded at keys gens writes no unit at. An origin of anything else says nothing of the file.
fn units(
    entries: BTreeMap<UnitKey, Entry>,
    origins: BTreeMap<String, String>,
    sources: &BTreeMap<String, SourceRecord>,
    adopted: &BTreeSet<String>,
) -> Result<(BTreeMap<UnitPath, WrittenUnit>, BTreeMap<UnitKey, Entry>)> {
    let origins: BTreeMap<UnitPath, Whence> = origins
        .into_iter()
        .map(|(unit, origin)| {
            let from = Whence::Recorded {
                origin: origin.parse()?,
                source: sources.get(&unit).copied().unwrap_or_default().into(),
                acquired: if adopted.contains(&unit) {
                    Acquired::Adopted
                } else {
                    Acquired::Wrote
                },
            };
            Ok((unit.parse()?, from))
        })
        .collect::<Result<_>>()?;
    let from = |unit: &UnitPath| {
        let around = || origins.iter().find(|(whole, _)| whole.covers(unit));
        let from = origins.get(unit).or_else(|| Some(around()?.1));
        from.cloned().unwrap_or(Whence::Unrecorded)
    };
    let mut units = BTreeMap::new();
    let mut unaddressed = BTreeMap::new();
    for (key, entry) in entries {
        if let Ok(unit) = UnitPath::try_from(&key) {
            let from = from(&unit);
            units.insert(unit, WrittenUnit { entry, from });
        } else {
            unaddressed.insert(key, entry);
        }
    }
    Ok((units, unaddressed))
}

impl TryFrom<&Written> for FileRecord {
    type Error = UnitKeyError;

    fn try_from(written: &Written) -> Result<Self, UnitKeyError> {
        Ok(match written {
            Written::Whole(text) => Self {
                registries: text
                    .registry
                    .iter()
                    .map(|registry| (text.origin.package().to_string(), registry.into()))
                    .collect(),
                text: Some(text.into()),
                ..Self::default()
            },
            Written::Values(values) => {
                let WrittenValues {
                    format: _,
                    units,
                    unaddressed: _,
                    comments: _,
                    made: _,
                    registries,
                    containers,
                    created,
                } = values;
                let mut origins = BTreeMap::new();
                let mut sources = BTreeMap::new();
                let mut adopted = BTreeSet::new();
                for (unit, written) in units {
                    let unit = unit.to_string();
                    match &written.from {
                        Whence::Recorded {
                            origin,
                            source,
                            acquired,
                        } => {
                            origins.insert(unit.clone(), stored(origin));
                            if *source != Source::Registry {
                                sources.insert(unit.clone(), (*source).into());
                            }
                            if *acquired == Acquired::Adopted {
                                adopted.insert(unit);
                            }
                        }
                        Whence::Unrecorded => {}
                    }
                }
                Self {
                    record: values.record()?,
                    origins,
                    registries: registries
                        .iter()
                        .map(|(package, registry)| (package.to_string(), registry.into()))
                        .collect(),
                    sources,
                    containers: containers
                        .iter()
                        .map(|(list, container)| (list.to_string(), container.into()))
                        .collect(),
                    adopted,
                    text: None,
                    created: *created,
                }
            }
        })
    }
}

fn stored(origin: &Origin) -> String {
    format!("{}/{}", origin.package(), origin.path())
}

impl TextRecord {
    fn kept(self) -> Result<Kept> {
        Ok(match (self.merged, self.seeded, self.adopted) {
            (None, false, false) => Kept::Written(self.hash.parse()?),
            (None, false, true) => Kept::Adopted(self.hash.parse()?),
            (None, true, false) => Kept::Seeded(self.hash.parse()?),
            (Some(lines), false, false) => Kept::Merged(lines.join("\n")),
            (_, true, true) | (Some(_), true, _) | (Some(_), _, true) => {
                return Err(BadRecord::KeptTwice);
            }
        })
    }
}

impl From<&WrittenText> for TextRecord {
    fn from(text: &WrittenText) -> Self {
        let lines = |base: &str| base.split('\n').map(str::to_owned).collect();
        let (seeded, adopted, merged) = match &text.kept {
            Kept::Written(_) => (false, false, None),
            Kept::Adopted(_) => (false, true, None),
            Kept::Seeded(_) => (true, false, None),
            Kept::Merged(base) => (false, false, Some(lines(base))),
        };
        Self {
            hash: text.kept.hash().to_string(),
            seeded,
            adopted,
            merged,
            origin: stored(&text.origin),
            source: text.source.into(),
        }
    }
}

impl ProvenanceRecord {
    fn parse(self) -> Result<Provenance> {
        Ok(Provenance {
            registry: RegistryName::from(self.registry),
            commit: self.commit.map(|commit| commit.parse()).transpose()?,
        })
    }
}

impl From<&Provenance> for ProvenanceRecord {
    fn from(provenance: &Provenance) -> Self {
        Self {
            registry: provenance.registry.to_string(),
            commit: provenance.commit.as_ref().map(ToString::to_string),
        }
    }
}

impl From<SourceRecord> for Source {
    fn from(source: SourceRecord) -> Self {
        match source {
            SourceRecord::Registry => Self::Registry,
            SourceRecord::Project => Self::Project,
            SourceRecord::Unregistered => Self::Unregistered,
        }
    }
}

impl From<Source> for SourceRecord {
    fn from(source: Source) -> Self {
        match source {
            Source::Registry => Self::Registry,
            Source::Project => Self::Project,
            Source::Unregistered => Self::Unregistered,
        }
    }
}

impl From<ContainerRecord> for Container {
    fn from(container: ContainerRecord) -> Self {
        match container {
            ContainerRecord::Members => Self::Members,
            ContainerRecord::Set => Self::Set,
            ContainerRecord::Keyed(by) => Self::Keyed(by),
        }
    }
}

impl From<&Container> for ContainerRecord {
    fn from(container: &Container) -> Self {
        match container {
            Container::Members => Self::Members,
            Container::Set => Self::Set,
            Container::Keyed(by) => Self::Keyed(by.clone()),
        }
    }
}

/// What gens last wrote into a project's files; nothing before its first sync.
///
/// # Errors
///
/// The file holds other data than gens writes.
pub fn load(root: &Path) -> Result<State, StateError> {
    let files: BTreeMap<PathBuf, FileRecord> = data::read(&root.join(STATE))?.unwrap_or_default();
    files
        .into_iter()
        .map(|(path, record)| {
            let file = ProjectFile::parse(path.to_string_lossy())?;
            match record.parse(&file) {
                Ok(written) => Ok((file, written)),
                Err(why) => Err(StateError::Record { file, why }),
            }
        })
        .collect()
}

/// The text of `.gens/state.ncl` holding a state.
///
/// # Errors
///
/// A file's path or a value has no Nickel form, or meros no key for a unit.
pub fn text(state: &State) -> Printed<String> {
    let files: BTreeMap<&Path, FileRecord> = state
        .iter()
        .map(|(file, written)| Ok((Path::new(file.as_str()), written.try_into()?)))
        .collect::<Result<_, UnitKeyError>>()
        .map_err(ser::Error::custom)?;
    data::file(HEADER, &files)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use gens_outputs::TextHash;

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn whole(fields: &str) -> TestResult<WrittenText> {
        let hash = TextHash::of(b"a\n");
        let record: FileRecord = serde_json::from_str(&format!(
            r#"{{"text":{{"hash":"{hash}",{fields}"origin":"rust/rust.ci","source":"registry"}}}}"#
        ))?;
        match record.parse(&ProjectFile::parse("a.toml")?)? {
            Written::Whole(text) => Ok(text),
            Written::Values(_) => Err("values".into()),
        }
    }

    #[test]
    fn a_state_an_older_gens_wrote_is_written_back_unchanged() -> TestResult {
        let stored = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stored");
        for written in ["0.4.2", "merged"] {
            let project = stored.join(written);
            let before = fs::read_to_string(project.join(STATE))?;
            assert_eq!(text(&load(&project)?)?, before, "{written}");
        }
        Ok(())
    }

    #[test]
    fn files_are_stored_in_the_order_of_their_paths() -> TestResult {
        let state = ["a-b/x.toml", "a/x.toml", "a.toml"].map(|file| {
            let written = Written::Whole(whole("").expect("reads"));
            (ProjectFile::parse(file).expect("a file"), written)
        });
        let stored = text(&state.into_iter().collect())?;
        let files: Vec<&str> = stored
            .lines()
            .filter_map(|line| line.strip_prefix("  \"")?.split_once("\" = {"))
            .map(|(file, _)| file)
            .collect();
        assert_eq!(files, ["a/x.toml", "a-b/x.toml", "a.toml"]);
        Ok(())
    }

    #[test]
    fn a_text_is_kept_one_way() {
        let hash = TextHash::of(b"a\n");
        for (fields, kept) in [
            ("", Kept::Written(hash)),
            (r#""adopted":true,"#, Kept::Adopted(hash)),
            (r#""seeded":true,"#, Kept::Seeded(hash)),
            (r#""merged":["a",""],"#, Kept::Merged("a\n".to_owned())),
        ] {
            assert_eq!(whole(fields).expect("reads").kept, kept);
        }
        assert!(whole(r#""seeded":true,"adopted":true,"#).is_err());
        assert!(whole(r#""seeded":true,"merged":["a"],"#).is_err());
        assert!(whole(r#""adopted":true,"merged":["a"],"#).is_err());
    }

    #[test]
    fn a_file_is_recorded_whole_or_by_its_values() {
        let file = ProjectFile::parse("a.toml").expect("a file");
        let hash = TextHash::of(b"a\n");
        let text = format!(r#""text":{{"hash":"{hash}","origin":"rust/rust.ci"}}"#);
        for (beside, reads) in [
            (r#""registries":{"rust":{"registry":"loqui"}}"#, true),
            (r#""origins":{"a":"rust/rust.a"}"#, false),
            (r#""containers":{"a":"Members"}"#, false),
            (r#""created":true"#, false),
        ] {
            let record: FileRecord =
                serde_json::from_str(&format!("{{{beside},{text}}}")).expect("reads");
            assert_eq!(record.parse(&file).is_ok(), reads, "{beside}");
        }
    }

    #[test]
    fn a_merged_text_comes_back_as_it_was() {
        for base in ["", "a", "a\n", "a\r\n\n\nb"] {
            let mut written = whole("").expect("reads");
            written.kept = Kept::Merged(base.to_owned());
            let record = TextRecord::from(&written);
            assert_eq!(record.kept().expect("reads"), written.kept);
        }
    }
}
