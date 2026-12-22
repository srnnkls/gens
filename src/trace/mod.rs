//! The trace workflow: the values an address covers, each with what the file holds, who set it,
//! the registries' default and what the next sync writes.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use meros::{Cause, Current, Entry, Force, Format, Outcome, Policy, Schema, Value, ValueCause};

use crate::Result;
use crate::declaration::{Declaration, Definition, Places, Proposal};
use crate::nickel::Nickel;
use crate::state::{self, Kept, State};
use crate::sync::{self, Changed, Existing};
use crate::target;
use crate::text::{self, Planned};
use crate::unit::{
    Container, Keys, Lineage, ProjectFile, Provenance, Source, UnitPath, UnitSite, short,
};

mod markdown;
mod terminal;

pub(crate) use markdown::markdown;
pub(crate) use terminal::Terminal;

/// A unit in a project file, written `FILE#UNIT`, or a whole file, `FILE`.
#[derive(Debug, Clone)]
pub(crate) struct Address {
    file: ProjectFile,
    unit: Option<UnitPath>,
}

/// What a trace reads: the project evaluated, or why it does not evaluate, which leaves the
/// record of the last sync.
pub(crate) enum Basis<'d> {
    Evaluated(&'d Declaration),
    Recorded(String),
}

/// The values an address covers, with whether gens created the file, and why the next sync is
/// unknown when it is.
#[derive(Debug)]
pub(crate) struct Trace {
    address: Address,
    parts: Vec<Part>,
    created: bool,
    unevaluated: Option<String>,
}

/// One value: a unit, or a file written whole; what the file holds and what the next sync
/// writes, as the file writes them; where it stands; how gens keeps it; where it comes from.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub(crate) unit: Option<UnitPath>,
    pub(crate) held: Option<String>,
    pub(crate) next: Option<String>,
    pub(crate) standing: Standing,
    pub(crate) acquired: Acquired,
    pub(crate) hold: Option<Hold>,
    pub(crate) lineage: Option<Lineage>,
    pub(crate) setter: Option<Setter>,
    pub(crate) proposed: Proposed,
    /// The file's table lacks a value the package declares in it, which no override takes away.
    pub(crate) drops_declared: bool,
}

/// Where a value stands against what gens wrote and what the next sync writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Standing {
    Written,
    Seeded,
    Declared,
    Absent,
    Replaced,
    Dropped,
    Released,
    Unexecutable,
    Forced(&'static str),
    Merged,
    Merging,
    Overlapping,
    Edited,
    Foreign,
    Deleted,
    Blocked(String),
    Added,
}

/// How gens keeps a value: in sync, written once, seeded whole until the project edits it, or
/// whole as one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    Kept,
    Seeded,
    Scaffold,
    Frozen,
    Merged,
}

/// Who set a value: a registry's entry; the project, at a place of its own when known; the
/// package, from values the project sets; nobody gens can name; or the file, outside gens.
#[derive(Debug, Clone)]
pub(crate) enum Setter {
    Registry,
    Project(Option<Place>),
    Through,
    Unregistered,
    File,
}

/// What the registries' entries alone write for a value: a value, shown, at a place; none, the
/// package reading an input the project sets; none at all; or unknown, without an evaluation.
#[derive(Debug, Clone)]
pub(crate) enum Proposed {
    Value {
        value: Option<String>,
        place: Option<Place>,
    },
    Input,
    None,
    Unknown,
}

/// A line of a file a value is written in: the file, the package directory's name it lies in,
/// none for the project's own, the path below it, and the line, from 1.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub(crate) file: PathBuf,
    pub(crate) dir: Option<String>,
    pub(crate) path: String,
    pub(crate) line: usize,
}

/// Why an address has no trace.
#[derive(Debug)]
pub(crate) enum Untraced {
    NothingWritten(ProjectFile),
    NotOwned(Address),
}

impl Address {
    pub(crate) fn new(file: ProjectFile, unit: Option<UnitPath>) -> Self {
        Self { file, unit }
    }
}

impl FromStr for Address {
    type Err = Box<dyn Error + Send + Sync>;

    fn from_str(text: &str) -> std::result::Result<Self, Self::Err> {
        let (file, unit) = match text.split_once('#') {
            Some((file, unit)) => (file, Some(unit.parse()?)),
            None => (text, None),
        };
        Ok(Self {
            file: ProjectFile::parse(file)?,
            unit,
        })
    }
}

/// The files positions lie in, read once each: an editor's unsaved text first, then the disk.
pub(crate) struct Texts {
    read: BTreeMap<PathBuf, Option<String>>,
}

impl Texts {
    pub(crate) fn new(drafts: &BTreeMap<PathBuf, String>) -> Self {
        Self {
            read: drafts
                .iter()
                .map(|(path, text)| (path.clone(), Some(text.clone())))
                .collect(),
        }
    }

    /// A definition as a place: its file named below its directory, and its line.
    pub(crate) fn place(&mut self, places: &Places, defined: &Definition) -> Place {
        let text = self
            .read
            .entry(defined.file.clone())
            .or_insert_with(|| fs::read_to_string(&defined.file).ok());
        let line = text.as_deref().map_or(1, |text| {
            text.get(..defined.span.start)
                .map_or(0, |before| before.matches('\n').count())
                + 1
        });
        let (dir, path) = places.shown(&defined.file);
        Place {
            file: defined.file.clone(),
            dir: dir.map(str::to_owned),
            path,
            line,
        }
    }
}

/// What a file holds, read once: list elements by meros's units, any other value by Nickel.
pub(crate) struct Held {
    nickel: Nickel,
    path: PathBuf,
    units: Option<BTreeMap<UnitPath, Value>>,
}

impl Held {
    /// Reads a file of `format`, units addressed by `schema`, from `bytes`: none when absent,
    /// `text` when an editor holds it.
    pub(crate) fn read(
        path: &Path,
        format: Format,
        schema: &Schema,
        bytes: Option<&[u8]>,
        text: Option<&str>,
    ) -> Result<Self> {
        let mut nickel = Nickel::new([]);
        if let Some(text) = text {
            nickel.source(path, text.to_owned());
        }
        let units = match bytes {
            Some(bytes) => Some(
                meros::units(format, bytes, schema)?
                    .into_iter()
                    .filter_map(|unit| match unit.current {
                        Current::Present(value) => {
                            Some(UnitPath::try_from(&unit.key).map(|unit| (unit, value)))
                        }
                        _ => None,
                    })
                    .collect::<std::result::Result<_, _>>()?,
            ),
            None => None,
        };
        Ok(Self {
            nickel,
            path: path.to_owned(),
            units,
        })
    }

    /// The value the file holds at a unit.
    pub(crate) fn at(&mut self, unit: &UnitPath) -> Option<Value> {
        let units = self.units.as_ref()?;
        if let Some(value) = units.get(unit) {
            return Some(value.clone());
        }
        let UnitPath::Declared(UnitSite::Value(keys)) = unit else {
            return None;
        };
        let value = self.nickel.data_at(&self.path, keys.as_slice()).ok()??;
        Some(from_json(value))
    }
}

fn from_json(value: serde_json::Value) -> Value {
    match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(boolean) => Value::Boolean(boolean),
        serde_json::Value::Number(number) => match number.as_i64() {
            Some(integer) => Value::Integer(integer),
            None => Value::Float(number.as_f64().unwrap_or(f64::NAN)),
        },
        serde_json::Value::String(text) => Value::String(text),
        serde_json::Value::Array(elements) => {
            Value::List(elements.into_iter().map(from_json).collect())
        }
        serde_json::Value::Object(members) => Value::Map(
            members
                .into_iter()
                .map(|(key, member)| (key, from_json(member)))
                .collect(),
        ),
    }
}

/// Reads the parts of the values gens declares and records, against one declaration and the
/// last state.
pub(crate) struct Reader<'a> {
    pub(crate) declaration: &'a Declaration,
    pub(crate) state: &'a State,
    pub(crate) texts: Texts,
    pub(crate) evaluated: bool,
}

impl Reader<'_> {
    /// The part of a unit, where the plan leaves it, with what the file holds there.
    pub(crate) fn part(
        &mut self,
        file: &ProjectFile,
        unit: &UnitPath,
        outcome: &Outcome,
        held: Option<&Value>,
        refused: Option<&str>,
    ) -> Part {
        let format = file.format().unwrap_or(Format::Json);
        let claimed = self.declaration.file(file);
        let claim = claimed.and_then(|claimed| claimed.claim(unit));
        let written = self.state.get(file);
        let entry = written.and_then(|written| {
            let text = unit.to_string();
            written
                .record
                .entries
                .iter()
                .find(|(key, _)| key.as_str() == text)
                .map(|(_, entry)| entry)
        });
        let element = matches!(unit, UnitPath::Element { .. });
        let next = claim.map(|claim| match unit {
            UnitPath::Element { literal, .. } => literal.clone(),
            UnitPath::Declared(_) => shown(&claim.declared.value, format),
        });
        let standing = match refused {
            Some(reason) => Standing::Blocked(reason.to_owned()),
            None if self.evaluated => standing(outcome, entry, claim.is_some()),
            None => recorded_standing(outcome, entry),
        };
        let next = match standing {
            Standing::Dropped | Standing::Released | Standing::Added => None,
            _ => next,
        };
        let keeping = match claim {
            Some(claim) => Some(if claim.declared.policy == Policy::CreateOnly {
                Hold::Seeded
            } else if frozen(&claim.declared.value, claimed, unit) {
                Hold::Frozen
            } else {
                Hold::Kept
            }),
            None => entry.map(|entry| match entry {
                Entry::Seeded { .. } => Hold::Seeded,
                Entry::Owned { .. } => Hold::Kept,
            }),
        };
        let lineage = self
            .declaration
            .lineage(file, unit)
            .or_else(|| self.state.lineage(file, unit));
        let (setter, proposed) = if let Some(claim) = claim {
            let setter = self.setter(claim.source, claim.set_in.as_ref());
            let proposed = self.proposed(claim.proposal.as_ref(), claim.source, element);
            (Some(setter), proposed)
        } else {
            let setter = match &lineage {
                Some(lineage) => Some(recorded_setter(lineage.source)),
                None => (standing == Standing::Added).then_some(Setter::File),
            };
            (setter, Proposed::Unknown)
        };
        let acquired = if written.is_some_and(|written| written.adopted.contains(unit)) {
            Acquired::Adopted
        } else {
            Acquired::Wrote
        };
        let drops_declared = matches!(unit, UnitPath::Declared(UnitSite::Listed(_)))
            && claim
                .zip(held)
                .is_some_and(|(claim, held)| !reaches(&claim.declared.value, held));
        Part {
            unit: Some(unit.clone()),
            held: held.map(|held| shown(held, format)),
            next,
            standing,
            acquired,
            hold: keeping,
            lineage,
            setter,
            proposed,
            drops_declared,
        }
    }

    /// The part of a file written whole, where its plan leaves it.
    pub(crate) fn text_part(&mut self, file: &ProjectFile, planned: Option<&Planned>) -> Part {
        let declared = self
            .declaration
            .texts()
            .find(|(declared, _)| *declared == file)
            .map(|(_, text)| text);
        let written = self
            .state
            .get(file)
            .and_then(|written| written.text.as_ref());
        let changed = planned.and_then(|planned| planned.changed.as_ref());
        let as_written = written.is_some_and(|written| {
            planned.and_then(|planned| planned.read.as_deref()) == Some(&*written.kept.hash())
        });
        let standing = match (changed, written) {
            (Some(changed), _) if self.evaluated => changed_standing(changed),
            (_, Some(written)) if matches!(written.kept, Kept::Seeded(_)) && !as_written => {
                Standing::Seeded
            }
            (_, Some(written)) if matches!(written.kept, Kept::Merged(_)) && !as_written => {
                Standing::Merged
            }
            (None, Some(_)) | (Some(Changed::Removed), _) => Standing::Written,
            (None, None) => Standing::Declared,
            (Some(_), _) => Standing::Edited,
        };
        let lineage = self
            .declaration
            .text_lineage(file)
            .or_else(|| self.state.get(file)?.text_lineage());
        let (setter, proposed, hold) = if let Some(text) = declared {
            let setter = self.setter(text.source, text.set_in.as_ref());
            let hold = match written.map(|written| &written.kept) {
                _ if text.policy == Policy::CreateOnly => Hold::Scaffold,
                Some(Kept::Merged(_)) => Hold::Merged,
                _ => Hold::Kept,
            };
            let proposed = self.proposed(text.proposal.as_ref(), text.source, false);
            (Some(setter), proposed, Some(hold))
        } else {
            let setter = lineage
                .as_ref()
                .map(|lineage| recorded_setter(lineage.source));
            let hold = written.map(|written| match written.kept {
                Kept::Seeded(_) => Hold::Scaffold,
                Kept::Merged(_) => Hold::Merged,
                Kept::Written(_) | Kept::Adopted(_) => Hold::Kept,
            });
            (setter, Proposed::Unknown, hold)
        };
        let acquired = if written.is_some_and(|text| matches!(text.kept, Kept::Adopted(_))) {
            Acquired::Adopted
        } else {
            Acquired::Wrote
        };
        Part {
            unit: None,
            held: None,
            next: None,
            standing,
            acquired,
            hold,
            lineage,
            setter,
            proposed,
            drops_declared: false,
        }
    }

    /// Who set a declared value: the project at its own place, when it has one outside every
    /// package.
    fn setter(&mut self, source: Source, set_in: Option<&Definition>) -> Setter {
        match (source, set_in) {
            (Source::Registry, _) => Setter::Registry,
            (Source::Unregistered, _) => Setter::Unregistered,
            (Source::Project, Some(set_in)) => {
                Setter::Project(Some(self.texts.place(&self.declaration.places, set_in)))
            }
            (Source::Project, None) => Setter::Through,
        }
    }

    fn proposed(&mut self, proposal: Option<&Proposal>, source: Source, element: bool) -> Proposed {
        match proposal {
            Some(Proposal::Value { value, defined }) => Proposed::Value {
                value: value
                    .as_ref()
                    .filter(|_| !element)
                    .map(|value| shown(value, Format::Json)),
                place: defined
                    .as_ref()
                    .map(|defined| self.texts.place(&self.declaration.places, defined)),
            },
            Some(Proposal::Input) => Proposed::Input,
            None if source == Source::Project => Proposed::None,
            None => Proposed::Unknown,
        }
    }
}

/// Whether a declared value is owned whole: a table, or a list not owned element by element.
fn frozen(
    value: &Value,
    claimed: Option<&crate::declaration::ClaimedFile>,
    unit: &UnitPath,
) -> bool {
    let UnitPath::Declared(UnitSite::Value(unit)) = unit else {
        return false;
    };
    match value {
        Value::Map(_) => true,
        Value::List(_) => claimed
            .and_then(|claimed| claimed.containers.get(unit))
            .is_none_or(|container| *container != Container::Set),
        _ => false,
    }
}

/// Whether an override can turn a declared value into `held`: it sets every value the package
/// declares, since Nickel merges records and takes no field away.
fn reaches(declared: &Value, held: &Value) -> bool {
    match (declared, held) {
        (Value::Map(declared), Value::Map(held)) => declared
            .iter()
            .all(|(key, value)| held.get(key).is_some_and(|held| reaches(value, held))),
        (Value::Map(_), _) => false,
        _ => true,
    }
}

fn standing(outcome: &Outcome, entry: Option<&Entry>, declared: bool) -> Standing {
    match outcome {
        Outcome::Unchanged => match entry {
            Some(Entry::Seeded { .. }) => Standing::Seeded,
            Some(Entry::Owned { .. }) => Standing::Written,
            None if declared => Standing::Declared,
            None => Standing::Added,
        },
        Outcome::Created => Standing::Absent,
        Outcome::Replaced => Standing::Replaced,
        Outcome::Removed => Standing::Dropped,
        Outcome::Released => Standing::Released,
        Outcome::Forced(cause) => Standing::Forced(sync::value_cause(*cause)),
        Outcome::Conflict(conflict) => conflict_standing(conflict.cause, entry.is_some()),
    }
}

/// Where a unit stands by the record alone: an empty declaration removes what still holds what
/// gens wrote and leaves the rest.
fn recorded_standing(outcome: &Outcome, entry: Option<&Entry>) -> Standing {
    match (outcome, entry) {
        (_, Some(Entry::Seeded { .. })) => Standing::Seeded,
        (Outcome::Removed, _) => Standing::Written,
        (Outcome::Unchanged, None) => Standing::Added,
        (Outcome::Conflict(conflict), _)
            if conflict.cause == Cause::Value(ValueCause::ForeignDeletion) =>
        {
            Standing::Deleted
        }
        _ => Standing::Edited,
    }
}

fn changed_standing(changed: &Changed) -> Standing {
    match changed {
        Changed::Created => Standing::Absent,
        Changed::Replaced => Standing::Replaced,
        Changed::Removed => Standing::Dropped,
        Changed::Released => Standing::Released,
        Changed::Merged => Standing::Merging,
        Changed::Marked | Changed::Overlaps => Standing::Overlapping,
        Changed::Executable => Standing::Unexecutable,
        Changed::Forced(cause) => Standing::Forced(sync::value_cause(*cause)),
        Changed::Conflict(cause, recorded) => conflict_standing(*cause, *recorded),
        Changed::Refused(reason) => Standing::Blocked(reason.clone()),
    }
}

fn conflict_standing(cause: Cause, recorded: bool) -> Standing {
    match cause {
        Cause::Value(ValueCause::ForeignEdit) if recorded => Standing::Edited,
        Cause::Value(ValueCause::ForeignEdit) => Standing::Foreign,
        Cause::Value(ValueCause::ForeignDeletion) => Standing::Deleted,
        cause => Standing::Blocked(sync::cause(cause).to_owned()),
    }
}

fn recorded_setter(source: Source) -> Setter {
    match source {
        Source::Registry => Setter::Registry,
        Source::Project => Setter::Project(None),
        Source::Unregistered => Setter::Unregistered,
    }
}

/// A value as a file of `format` writes it, inline, cut after a screen's third.
pub(crate) fn shown(value: &Value, format: Format) -> String {
    const WIDTH: usize = 40;
    let mut text = String::new();
    inline(value, format, &mut text);
    if text.chars().count() > WIDTH {
        let cut: String = text.chars().take(WIDTH - 1).collect();
        format!("{cut}…")
    } else {
        text
    }
}

fn inline(value: &Value, format: Format, into: &mut String) {
    match value {
        Value::Map(members) => {
            let toml = format == Format::Toml;
            into.push_str(if toml { "{ " } else { "{" });
            for (index, (key, member)) in members.iter().enumerate() {
                if index > 0 {
                    into.push_str(", ");
                }
                if toml {
                    let _ = write!(into, "{} = ", Keys::top(key));
                } else {
                    into.push_str(&serde_json::Value::String(key.clone()).to_string());
                    into.push_str(": ");
                }
                inline(member, format, into);
            }
            into.push_str(if toml { " }" } else { "}" });
        }
        Value::List(elements) => {
            into.push('[');
            for (index, element) in elements.iter().enumerate() {
                if index > 0 {
                    into.push_str(", ");
                }
                inline(element, format, into);
            }
            into.push(']');
        }
        Value::String(text) => into.push_str(&serde_json::Value::String(text.clone()).to_string()),
        Value::Integer(integer) => {
            let _ = write!(into, "{integer}");
        }
        Value::BigInteger(text) => into.push_str(text),
        Value::Float(float) => {
            let _ = write!(into, "{float:?}");
        }
        Value::Boolean(boolean) => {
            let _ = write!(into, "{boolean}");
        }
        Value::Datetime(datetime) => into.push_str(datetime.as_str()),
        Value::Null => into.push_str("null"),
    }
}

/// Traces an address: every value it covers, by the plan of the next sync, or by the record of
/// the last when the project does not evaluate. `held` stands in for the file's text, as an
/// editor holds it; `drafts` for the Nickel files an editor holds.
pub(crate) fn trace(
    root: &Path,
    basis: &Basis<'_>,
    address: Address,
    held: Option<&str>,
    drafts: &BTreeMap<PathBuf, String>,
) -> Result<Trace> {
    let unevaluated_declaration = Declaration::default();
    let (declaration, unevaluated) = match basis {
        Basis::Evaluated(declaration) => (*declaration, None),
        Basis::Recorded(error) => (&unevaluated_declaration, Some(error.clone())),
    };
    let read = |file: &ProjectFile| match held.filter(|_| *file == address.file) {
        Some(held) => Ok(Some(held.as_bytes().to_vec())),
        None => sync::held(root, file),
    };
    let state = target::apart(root, declaration, state::load(root)?, read)?;
    let mut reader = Reader {
        declaration,
        state: &state,
        texts: Texts::new(drafts),
        evaluated: unevaluated.is_none(),
    };
    let file = &address.file;
    let written = state.get(file);
    let whole = declaration.text_lineage(file).is_some()
        || written.is_some_and(|written| written.text.is_some());
    let parts = if whole {
        if address.unit.is_some() {
            return Err(Untraced::NotOwned(address).into());
        }
        let planned = text::plan(root, declaration, &state, &Existing::Leave)?;
        let planned = planned.iter().find(|planned| planned.file == *file);
        vec![reader.text_part(file, planned)]
    } else {
        let Some(target) = target::targets(root, declaration, &state)?
            .into_iter()
            .find(|target| target.file == file.under(root))
        else {
            return Err(Untraced::NothingWritten(file.clone()).into());
        };
        let bytes = read(file)?;
        let mut current = Held::read(
            &target.file,
            target.format,
            &target.schema,
            bytes.as_deref(),
            held,
        )?;
        let plan = meros::plan(&meros::read_bytes(vec![(target, bytes)])?, &Force::Off)?;
        let refused = match basis {
            Basis::Evaluated(declaration) => sync::refused(root, declaration, &state)?
                .into_iter()
                .filter(|(refused, _, _)| *refused == file)
                .map(|(_, unit, reason)| (UnitPath::from(unit.clone()), reason.to_owned()))
                .collect(),
            Basis::Recorded(_) => BTreeMap::new(),
        };
        let mut parts = Vec::new();
        for (key, outcome) in plan.targets().flat_map(meros::TargetPlan::outcomes) {
            let unit = UnitPath::try_from(key)?;
            if address
                .unit
                .as_ref()
                .is_some_and(|address| !address.covers(&unit))
            {
                continue;
            }
            let part = reader.part(
                file,
                &unit,
                outcome,
                current.at(&unit).as_ref(),
                refused.get(&unit).map(String::as_str),
            );
            if part.standing == Standing::Added
                && !owned_container(&state, declaration, file, &unit)
            {
                continue;
            }
            parts.push(part);
        }
        parts
    };
    if parts.is_empty() {
        return Err(Untraced::NotOwned(address).into());
    }
    Ok(Trace {
        created: address.unit.is_none() && written.is_some_and(|written| written.created),
        address,
        parts,
        unevaluated,
    })
}

/// Whether a value gens did not write lies in a table or list gens writes into member by member.
fn owned_container(
    state: &State,
    declaration: &Declaration,
    file: &ProjectFile,
    unit: &UnitPath,
) -> bool {
    let containers = target::containers(declaration.file(file), state.get(file));
    containers
        .into_keys()
        .map(UnitPath::from)
        .any(|container| container != *unit && container.covers(unit))
}

/// How gens came to hold a value as its own: by writing it, or by adopting it as the file held
/// it, which lasts until gens writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acquired {
    Wrote,
    Adopted,
}

/// Where a value stands, as a color shows it.
#[derive(Clone, Copy)]
pub(crate) enum Tone {
    Settled,
    Pending,
    Conflict,
    Quiet,
}

impl Standing {
    /// What the standing says, with what the file holds and what gens writes there; the same
    /// words in a trace, a hover and a sync's report line.
    fn said(&self, held: Option<&str>, next: Option<&str>, came: Acquired) -> (Tone, String) {
        let next = next.unwrap_or("the package's version");
        let wrote = match came {
            Acquired::Wrote => "wrote",
            Acquired::Adopted => "adopted",
        };
        match self {
            Self::Written => (
                Tone::Settled,
                match came {
                    Acquired::Wrote => "as gens wrote it".to_owned(),
                    Acquired::Adopted => "adopted by gens as the file held it".to_owned(),
                },
            ),
            Self::Seeded => (
                Tone::Settled,
                "seeded by gens, the project's since".to_owned(),
            ),
            Self::Declared => (
                Tone::Settled,
                "holds what gens writes, but gens did not write it".to_owned(),
            ),
            Self::Absent => (
                Tone::Pending,
                format!("not in the file; gens writes {next}"),
            ),
            Self::Replaced => (
                Tone::Pending,
                format!("as gens {wrote} it; gens now writes {next}"),
            ),
            Self::Dropped => (
                Tone::Pending,
                format!("as gens {wrote} it; no package writes it any more, so gens removes it"),
            ),
            Self::Released => (
                Tone::Pending,
                "no package writes it any more; gens leaves it to the project".to_owned(),
            ),
            Self::Unexecutable => (
                Tone::Pending,
                format!("as gens {wrote} it, but not executable; gens sets its execute bits"),
            ),
            Self::Forced(cause) => (
                Tone::Pending,
                format!("{cause}; gens writes {next} over it"),
            ),
            Self::Merged => (
                Tone::Settled,
                "the project's edits, merged with what gens writes".to_owned(),
            ),
            Self::Merging => (
                Tone::Pending,
                "edited by the project; gens merges what the package changes into it".to_owned(),
            ),
            Self::Overlapping => (
                Tone::Conflict,
                "the package changes lines the project edited".to_owned(),
            ),
            Self::Edited => (
                Tone::Conflict,
                match held {
                    Some(held) => {
                        format!("edited to {held} since gens {wrote} it; gens would write {next}")
                    }
                    None => format!("edited since gens {wrote} it; gens would write {next}"),
                },
            ),
            Self::Foreign => (
                Tone::Conflict,
                match held {
                    Some(held) => format!("{held} set outside gens; gens would write {next}"),
                    None => format!("set outside gens; gens would write {next}"),
                },
            ),
            Self::Deleted => (
                Tone::Conflict,
                format!("deleted since gens {wrote} it; gens would write {next}"),
            ),
            Self::Blocked(reason) => (Tone::Conflict, reason.clone()),
            Self::Added => (Tone::Quiet, "added in the file, not gens's".to_owned()),
        }
    }
}

/// How a value's standing is settled: adopt a value both sides agree on; choose between the
/// file's value, kept as it can be, and the package's; or write a deleted value again.
#[derive(Debug, Clone)]
pub(crate) enum Resolution {
    Adopt,
    Choose(Keep),
    /// As `Choose`, or by merging what the package changes into the file.
    Merge(Keep),
    /// Marks both versions of the lines both change in the file, or takes the package's.
    Mark,
    Restore,
}

/// How the file's value can be kept: by `--keep`; by changing the line of `gens.ncl` that sets
/// it; by setting, in `gens.ncl`, the package path the package computes it from; by changing the
/// values the package computes it from; or not from `gens.ncl` at all.
#[derive(Debug, Clone)]
pub(crate) enum Keep {
    Flag,
    Change(Place),
    Derived(String),
    Inputs,
    Unreachable,
}

impl Resolution {
    /// The resolution in full, naming the values and the commands.
    fn said(&self, held: Option<&str>, next: Option<&str>) -> String {
        let held = held.unwrap_or("the file's version");
        let next = next.unwrap_or("the package's version");
        let replace = format!("to write {next}, run gens sync --replace");
        match self {
            Self::Adopt => "to have gens keep it in sync, run gens sync --adopt".to_owned(),
            Self::Restore => format!("to write {next} again, run gens sync --replace"),
            Self::Merge(keep) => format!(
                "to merge what the package changes into it, run gens sync --merge; {}",
                Self::Choose(keep.clone()).said(Some(held), Some(next))
            ),
            Self::Mark => {
                format!("to mark both versions in the file, run gens sync --merge; {replace}")
            }
            Self::Choose(Keep::Flag) => format!("to keep {held}, run gens sync --keep; {replace}"),
            Self::Choose(Keep::Change(place)) => {
                format!("to keep {held}, change {}; {replace}", plain(place))
            }
            Self::Choose(Keep::Derived(path)) => format!(
                "to keep {held}, set {path} in gens.ncl so the package computes it; {replace}"
            ),
            Self::Choose(Keep::Inputs) => format!(
                "to keep {held}, change the values gens.ncl sets that the package computes it from; {replace}"
            ),
            Self::Choose(Keep::Unreachable) => {
                format!("gens.ncl cannot keep {held}, since no override reaches it; {replace}")
            }
        }
    }

    /// The resolution as a sync's report line ends: the flags that settle it.
    fn flags(&self) -> String {
        match self {
            Self::Adopt => "--adopt takes it over".to_owned(),
            Self::Restore => "--replace writes it again".to_owned(),
            Self::Merge(keep) => {
                format!("--merge merges it, {}", Self::Choose(keep.clone()).flags())
            }
            Self::Mark => "--merge marks both versions in it, --replace replaces it".to_owned(),
            Self::Choose(Keep::Flag) => "--keep keeps it, --replace replaces it".to_owned(),
            Self::Choose(Keep::Change(place)) => {
                format!("change {} to keep it, --replace replaces it", plain(place))
            }
            Self::Choose(Keep::Derived(path)) => {
                format!("set {path} to keep it, --replace replaces it")
            }
            Self::Choose(Keep::Inputs | Keep::Unreachable) => "--replace replaces it".to_owned(),
        }
    }
}

impl Hold {
    fn said(self) -> &'static str {
        match self {
            Self::Kept => "kept in sync",
            Self::Seeded => "seeded once",
            Self::Scaffold => "seeded, gens's until the project edits it",
            Self::Frozen => "frozen as one value",
            Self::Merged => "merged with the project's edits",
        }
    }
}

impl Part {
    /// Where an override in `gens.ncl` can give the package the file's value.
    pub(crate) fn keepable(&self) -> Option<&Lineage> {
        self.lineage
            .as_ref()
            .filter(|lineage| lineage.keepable() && !self.drops_declared)
    }

    /// How the value's standing is settled, when it needs settling.
    pub(crate) fn resolution(&self) -> Option<Resolution> {
        Some(match self.standing {
            Standing::Declared => Resolution::Adopt,
            Standing::Deleted => Resolution::Restore,
            Standing::Overlapping => Resolution::Mark,
            Standing::Edited | Standing::Foreign => {
                let settle = if self.unit.is_none() && self.standing == Standing::Edited {
                    Resolution::Merge
                } else {
                    Resolution::Choose
                };
                settle(match (&self.setter, &self.lineage) {
                    _ if self.keepable().is_some() => Keep::Flag,
                    (Some(Setter::Registry), Some(lineage)) if lineage.origin.is_derived() => {
                        Keep::Derived(lineage.origin.to_string())
                    }
                    (Some(Setter::Project(Some(place))), _) => Keep::Change(place.clone()),
                    (Some(Setter::Through), _) => Keep::Inputs,
                    _ => Keep::Unreachable,
                })
            }
            _ => return None,
        })
    }

    /// The resolution in full, for a trace and a hover.
    fn resolution_said(&self) -> Option<String> {
        Some(
            self.resolution()?
                .said(self.held.as_deref(), self.next.as_deref()),
        )
    }

    /// The standing as words, with its tone.
    fn standing_said(&self) -> (Tone, String) {
        self.standing
            .said(self.held.as_deref(), self.next.as_deref(), self.acquired)
    }

    /// The standing and the flags that settle it, as a sync's report line says them.
    pub(crate) fn conflict_said(&self) -> (String, Option<String>) {
        (
            self.standing_said().1,
            self.resolution().map(|resolution| resolution.flags()),
        )
    }

    fn registry(&self) -> Option<&Provenance> {
        self.lineage.as_ref()?.registry.as_ref()
    }

    /// The registry, its commit, and the place, as one phrase; the place's directory named when
    /// it is not the registry's.
    fn default_at(&self, place: Option<&Place>, link: &dyn Fn(&Place) -> String) -> String {
        let mut parts = Vec::new();
        if let Some(registry) = self.registry() {
            parts.push(registry.registry.clone());
            if let Some(commit) = &registry.commit {
                parts.push(short(commit).to_owned());
            }
        }
        if let Some(place) = place {
            match &place.dir {
                Some(dir)
                    if self
                        .registry()
                        .is_none_or(|registry| registry.registry != *dir) =>
                {
                    parts.push(format!("{dir}:{}", link(place)));
                }
                _ => parts.push(link(place)),
            }
        }
        parts.join(" ")
    }

    /// The default line: the registries' value and where they write it.
    fn proposed_said(
        &self,
        code: &dyn Fn(&str) -> String,
        link: &dyn Fn(&Place) -> String,
    ) -> Option<String> {
        Some(match &self.proposed {
            Proposed::Value { value, place } => {
                let at = self.default_at(place.as_ref(), link);
                match value {
                    Some(value) if at.is_empty() => code(value),
                    Some(value) => format!("{}, {at}", code(value)),
                    None => at,
                }
            }
            Proposed::Input => {
                let at = self.default_at(None, link);
                if at.is_empty() {
                    "none, an input the project sets".to_owned()
                } else {
                    format!("none, an input the project sets; {at}")
                }
            }
            Proposed::None => "none, the project adds it".to_owned(),
            Proposed::Unknown => match self.setter {
                Some(Setter::Unregistered) => {
                    "none, no registry entry provides the package".to_owned()
                }
                _ => return None,
            },
        })
    }

    /// Who set the value, as a phrase after the value.
    fn setter_said(&self, link: &dyn Fn(&Place) -> String) -> Option<String> {
        Some(match self.setter.as_ref()? {
            Setter::Registry => {
                let registry = self
                    .registry()
                    .map_or("the registry", |registry| registry.registry.as_str());
                format!("{registry} default")
            }
            Setter::Project(Some(place)) => format!("set in {}", link(place)),
            Setter::Project(None) => "set in gens.ncl".to_owned(),
            Setter::Through => "set through the package, from values the project sets".to_owned(),
            Setter::Unregistered => "from no registry entry".to_owned(),
            Setter::File => return None,
        })
    }

    /// Who set the value, as a row of a trace over several values says it: a registry's default
    /// with where it is written.
    fn row_said(&self, link: &dyn Fn(&Place) -> String) -> Vec<String> {
        match (&self.setter, &self.proposed) {
            (
                Some(Setter::Registry),
                Proposed::Value {
                    place: Some(place), ..
                },
            ) => vec![format!("default, {}", self.default_at(Some(place), link))],
            _ => self.setter_said(link).into_iter().collect(),
        }
    }

    /// The Nickel path to override the value at, with how gens keeps it.
    fn path_said(&self, code: &dyn Fn(&str) -> String) -> Option<String> {
        let origin = &self.lineage.as_ref()?.origin;
        let path = if origin.is_derived() {
            format!("computed from {}", code(&origin.to_string()))
        } else {
            code(&origin.to_string())
        };
        Some(match self.hold {
            Some(hold) => format!("{path}, {}", hold.said()),
            None => path,
        })
    }

    /// Who set the value, for a sync's report line.
    pub(crate) fn said_briefly(&self) -> Option<String> {
        self.setter_said(&plain)
    }

    /// The part's key below an address and what the file holds there: a list element by its
    /// value, and whether the file holds it.
    fn columns(&self, address: Option<&UnitPath>) -> (String, Cell) {
        let Some(unit) = &self.unit else {
            return (String::new(), Cell::Value(None));
        };
        let below = address.map_or_else(
            || unit.keys().to_string(),
            |address| unit.keys().below(address.keys()),
        );
        let cell = match unit {
            UnitPath::Element { literal, .. } => Cell::Element {
                literal: literal.clone(),
                present: self.held.is_some(),
            },
            UnitPath::Declared(_) => Cell::Value(self.held.clone()),
        };
        match unit {
            UnitPath::Declared(UnitSite::Listed(listed)) => (below + &listed.selector(), cell),
            _ => (below, cell),
        }
    }
}

/// What a row shows the file holding: a value, absent when none, or a list element.
enum Cell {
    Value(Option<String>),
    Element { literal: String, present: bool },
}

impl Cell {
    fn shown(&self, code: &dyn Fn(&str) -> String) -> String {
        match self {
            Self::Value(Some(held)) => format!("= {}", code(held)),
            Self::Value(None) => "absent".to_owned(),
            Self::Element {
                literal,
                present: true,
            } => code(literal),
            Self::Element {
                literal,
                present: false,
            } => format!("{}, absent", code(literal)),
        }
    }
}

fn plain(place: &Place) -> String {
    format!("{}:{}", place.path, place.line)
}

impl Trace {
    /// How gens came to hold its settled parts, as a header names it.
    fn settled_said(&self) -> String {
        let adopted = self
            .parts
            .iter()
            .any(|part| part.acquired == Acquired::Adopted);
        let wrote = self
            .parts
            .iter()
            .any(|part| part.acquired == Acquired::Wrote);
        let how = match (wrote, adopted) {
            (true, true) => "wrote or adopted",
            (false, true) => "adopted",
            _ => "wrote",
        };
        let them = if self.parts.len() == 1 { "it" } else { "them" };
        format!("as gens {how} {them}")
    }

    /// Whether every part stands where gens wrote or adopted it.
    fn settled(&self) -> bool {
        self.parts
            .iter()
            .all(|part| part.standing == Standing::Written)
    }

    fn note(&self) -> Option<String> {
        let error = self.unevaluated.as_ref()?;
        let first = error.lines().next().unwrap_or_default();
        Some(format!(
            "the project does not evaluate, so this is the last sync's record: {first}"
        ))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        match &self.unit {
            Some(unit) => write!(f, "#{unit}"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for Untraced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingWritten(file) => write!(f, "{file}: gens writes nothing into it"),
            Self::NotOwned(address) => write!(f, "{address}: gens writes no value there"),
        }
    }
}

impl Error for Untraced {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_show_inline_as_their_file_writes_them() {
        let table = Value::Map(BTreeMap::from([("a-b".to_owned(), Value::Integer(1))]));
        assert_eq!(shown(&table, Format::Toml), "{ a-b = 1 }");
        assert_eq!(shown(&table, Format::Json), r#"{"a-b": 1}"#);
        let long = Value::String("x".repeat(60));
        let cut = shown(&long, Format::Toml);
        assert_eq!(cut.chars().count(), 40);
        assert!(cut.ends_with('…'));
    }

    const HELD: Option<&str> = Some("120");
    const NEXT: Option<&str> = Some("100");

    fn place() -> Place {
        Place {
            file: PathBuf::from("/project/gens.ncl"),
            dir: None,
            path: "gens.ncl".to_owned(),
            line: 5,
        }
    }

    /// A value gens wrote from loqui's default, `rust.format.max_width`, as `setter` set it.
    fn part(setter: Setter, proposed: Proposed, origin: crate::unit::Origin) -> Part {
        Part {
            unit: None,
            held: HELD.map(str::to_owned),
            next: NEXT.map(str::to_owned),
            standing: Standing::Written,
            acquired: Acquired::Wrote,
            hold: Some(Hold::Kept),
            lineage: Some(Lineage {
                origin,
                registry: Some(Provenance {
                    registry: "loqui".to_owned(),
                    commit: Some("613f0bbcd3a9".to_owned()),
                }),
                source: Source::Registry,
            }),
            setter: Some(setter),
            proposed,
            drops_declared: false,
        }
    }

    fn standings(page: &mut String) {
        page.push_str("standing\n");
        let standings = [
            Standing::Written,
            Standing::Seeded,
            Standing::Declared,
            Standing::Absent,
            Standing::Replaced,
            Standing::Dropped,
            Standing::Released,
            Standing::Unexecutable,
            Standing::Forced("holds a comment"),
            Standing::Merged,
            Standing::Merging,
            Standing::Overlapping,
            Standing::Edited,
            Standing::Foreign,
            Standing::Deleted,
            Standing::Blocked("the member sets lints of its own".to_owned()),
            Standing::Added,
        ];
        for standing in standings {
            let wrote = standing.said(HELD, NEXT, Acquired::Wrote).1;
            let adopted = standing.said(HELD, NEXT, Acquired::Adopted).1;
            if wrote == adopted {
                let _ = writeln!(page, "  {standing:?}: {wrote}");
            } else {
                let _ = writeln!(page, "  {standing:?}: {wrote} | adopted: {adopted}");
            }
        }
        page.push_str("keeping\n");
        for hold in [
            Hold::Kept,
            Hold::Seeded,
            Hold::Scaffold,
            Hold::Frozen,
            Hold::Merged,
        ] {
            let _ = writeln!(page, "  {hold:?}: {}", hold.said());
        }
    }

    fn setters(page: &mut String) {
        page.push_str("who set it / the default\n");
        let default = Place {
            file: PathBuf::from("/store/rust/rustfmt.toml"),
            dir: Some("loqui".to_owned()),
            path: "rust/rustfmt.toml".to_owned(),
            line: 2,
        };
        let cases = [
            (
                Setter::Registry,
                Proposed::Value {
                    value: Some("100".to_owned()),
                    place: Some(default),
                },
            ),
            (Setter::Project(Some(place())), Proposed::Input),
            (Setter::Project(None), Proposed::None),
            (Setter::Through, Proposed::Unknown),
            (Setter::Unregistered, Proposed::Unknown),
        ];
        let max_width = crate::unit::Origin::new("rust", "rust.format.max_width");
        for (setter, proposed) in cases {
            let part = part(setter, proposed, max_width.clone());
            let said = part.setter_said(&plain).unwrap_or_default();
            let default = part
                .proposed_said(&|text| text.to_owned(), &plain)
                .unwrap_or_default();
            let _ = writeln!(page, "  {said} / {default}");
        }
        page.push_str("path\n");
        for origin in [
            crate::unit::Origin::new("rust", "rust.format.max_width"),
            crate::unit::Origin::derived("github", "github.rulesets"),
        ] {
            let part = part(Setter::Registry, Proposed::Unknown, origin);
            let said = part.path_said(&|text| text.to_owned()).unwrap_or_default();
            let _ = writeln!(page, "  {said}");
        }
    }

    fn resolutions(page: &mut String) {
        page.push_str("resolution, in a trace / ending a sync line\n");
        let resolutions = [
            Resolution::Adopt,
            Resolution::Restore,
            Resolution::Choose(Keep::Flag),
            Resolution::Choose(Keep::Change(place())),
            Resolution::Choose(Keep::Derived("github.rulesets".to_owned())),
            Resolution::Choose(Keep::Inputs),
            Resolution::Choose(Keep::Unreachable),
            Resolution::Merge(Keep::Flag),
            Resolution::Mark,
        ];
        for resolution in resolutions {
            let _ = writeln!(page, "  {}", resolution.said(HELD, NEXT));
            let _ = writeln!(page, "  {}", resolution.flags());
        }
    }

    /// Every phrase a value's standing, its keeping, who set it, its path and its resolution can
    /// print, on one page.
    fn catalog() -> String {
        let mut page = String::new();
        standings(&mut page);
        setters(&mut page);
        resolutions(&mut page);
        page
    }

    #[test]
    fn every_phrase_reads_as_the_catalog_says() {
        assert_eq!(catalog(), CATALOG);
    }

    const CATALOG: &str = r#"standing
  Written: as gens wrote it | adopted: adopted by gens as the file held it
  Seeded: seeded by gens, the project's since
  Declared: holds what gens writes, but gens did not write it
  Absent: not in the file; gens writes 100
  Replaced: as gens wrote it; gens now writes 100 | adopted: as gens adopted it; gens now writes 100
  Dropped: as gens wrote it; no package writes it any more, so gens removes it | adopted: as gens adopted it; no package writes it any more, so gens removes it
  Released: no package writes it any more; gens leaves it to the project
  Unexecutable: as gens wrote it, but not executable; gens sets its execute bits | adopted: as gens adopted it, but not executable; gens sets its execute bits
  Forced("holds a comment"): holds a comment; gens writes 100 over it
  Merged: the project's edits, merged with what gens writes
  Merging: edited by the project; gens merges what the package changes into it
  Overlapping: the package changes lines the project edited
  Edited: edited to 120 since gens wrote it; gens would write 100 | adopted: edited to 120 since gens adopted it; gens would write 100
  Foreign: 120 set outside gens; gens would write 100
  Deleted: deleted since gens wrote it; gens would write 100 | adopted: deleted since gens adopted it; gens would write 100
  Blocked("the member sets lints of its own"): the member sets lints of its own
  Added: added in the file, not gens's
keeping
  Kept: kept in sync
  Seeded: seeded once
  Scaffold: seeded, gens's until the project edits it
  Frozen: frozen as one value
  Merged: merged with the project's edits
who set it / the default
  loqui default / 100, loqui 613f0bb rust/rustfmt.toml:2
  set in gens.ncl:5 / none, an input the project sets; loqui 613f0bb
  set in gens.ncl / none, the project adds it
  set through the package, from values the project sets / 
  from no registry entry / none, no registry entry provides the package
path
  rust.format.max_width, kept in sync
  computed from github.rulesets, kept in sync
resolution, in a trace / ending a sync line
  to have gens keep it in sync, run gens sync --adopt
  --adopt takes it over
  to write 100 again, run gens sync --replace
  --replace writes it again
  to keep 120, run gens sync --keep; to write 100, run gens sync --replace
  --keep keeps it, --replace replaces it
  to keep 120, change gens.ncl:5; to write 100, run gens sync --replace
  change gens.ncl:5 to keep it, --replace replaces it
  to keep 120, set github.rulesets in gens.ncl so the package computes it; to write 100, run gens sync --replace
  set github.rulesets to keep it, --replace replaces it
  to keep 120, change the values gens.ncl sets that the package computes it from; to write 100, run gens sync --replace
  --replace replaces it
  gens.ncl cannot keep 120, since no override reaches it; to write 100, run gens sync --replace
  --replace replaces it
  to merge what the package changes into it, run gens sync --merge; to keep 120, run gens sync --keep; to write 100, run gens sync --replace
  --merge merges it, --keep keeps it, --replace replaces it
  to mark both versions in the file, run gens sync --merge; to write 100, run gens sync --replace
  --merge marks both versions in it, --replace replaces it
"#;
}
