//! The trace workflow: the values an address covers, each with what the file holds, who set it,
//! the registries' default and what the next sync writes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use meros::{Entry, Force, Format, Policy, Target, Value, ValueCause};

use crate::address::{Address, Extent};
use crate::declaration::{Claim, ClaimedFile, ClaimedText, ClaimedValues, Declaration};
use crate::file::{DataFormat, ProjectFile};
use crate::held::{HeldFile, HeldValues};
use crate::origin::{Lineage, Provenance, Reach, Source};
use crate::output::{Definition, Proposal, Setting};
use crate::state::{Acquired, Kept, State, Written, WrittenValues};
use crate::sync::{self, Settle, SyncError, UnitChange, UnitConflict};
use crate::target;
use crate::text::{PlannedText, TextChange, TextConflict, TextStep, WholeFile, Wrote};
use crate::unit::{Container, Keys, UnitPath, UnitSite};

mod markdown;
mod terminal;

pub use markdown::markdown;
pub use terminal::Terminal;

/// What a trace reads: the project evaluated, or why it does not evaluate, which leaves the
/// record of the last sync.
#[derive(Debug)]
pub enum Basis<'d> {
    /// The project evaluated.
    Evaluated(&'d Declaration),
    /// Why it does not evaluate.
    Recorded(String),
}

/// An address in a file gens writes, to trace.
#[derive(Debug)]
pub struct Tracing<'a> {
    address: &'a Address,
    basis: &'a Basis<'a>,
    state: &'a State,
    file: Traced<'a>,
}

/// The file a trace lies in.
#[derive(Debug)]
enum Traced<'a> {
    Values(Target),
    Whole(WholeFile<'a>),
}

/// The values an address covers, with whether gens created the file, and why the next sync is
/// unknown when it is.
#[derive(Debug)]
pub struct Trace<L = Line> {
    address: Address,
    parts: Vec<Part<L>>,
    created: bool,
    unevaluated: Option<String>,
}

/// One value: a unit, or a file written whole; where it stands; how gens keeps it; where it
/// comes from.
#[derive(Debug, Clone)]
pub(crate) struct Part<L = Line> {
    subject: Subject,
    standing: Standing,
    acquired: Acquired,
    hold: Option<Hold>,
    lineage: Option<Lineage>,
    setter: Option<Setter<L>>,
    proposed: Proposed<L>,
}

/// What a part tells of.
#[derive(Debug, Clone)]
enum Subject {
    File,
    Unit(UnitValue),
}

/// A unit with what the file holds and what the next sync writes, as the file writes them.
#[derive(Debug, Clone)]
struct UnitValue {
    unit: UnitPath,
    held: Option<String>,
    next: Option<String>,
    /// The file's table lacks a value the package declares in it, which no override takes away.
    drops_declared: bool,
}

/// Where a value stands against what gens wrote and what the next sync writes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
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
enum Hold {
    Kept,
    Seeded,
    Scaffold,
    Frozen,
    Merged,
}

/// Who set a value: a registry's entry; the project, at a place of its own when known; the
/// package, from values the project sets; nobody gens can name; or the file, outside gens.
#[derive(Debug, Clone)]
enum Setter<L> {
    Registry,
    Project(Option<Place<L>>),
    Through,
    Unregistered,
    File,
}

/// What the registries' entries alone write for a value: a value, shown, at a place; none, the
/// package reading an input the project sets; none at all; or unknown, without an evaluation.
#[derive(Debug, Clone)]
enum Proposed<L> {
    Value {
        value: Option<String>,
        place: Option<Place<L>>,
    },
    Input,
    None,
    Unknown,
}

/// Where a value is written: the file, the package directory's name it lies in, none for the
/// project's own, the path below it, and where in the file.
#[derive(Debug, Clone)]
struct Place<L = Line> {
    file: PathBuf,
    dir: Option<String>,
    path: String,
    at: L,
}

/// A place in a file by its byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offset(usize);

/// A place in a file by its line, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line(usize);

/// Why an address has no trace.
#[derive(Debug, thiserror::Error)]
pub enum TraceError {
    /// gens writes nothing into its file.
    #[error("{0}: gens writes nothing into it")]
    NothingWritten(ProjectFile),
    /// gens writes into its file, but not there.
    #[error("{0}: gens writes no value there")]
    NotOwned(Address),
    /// The next sync of its file fails.
    #[error(transparent)]
    Sync(#[from] SyncError),
}

impl Basis<'_> {
    fn declaration(&self) -> Option<&Declaration> {
        match self {
            Self::Evaluated(declaration) => Some(declaration),
            Self::Recorded(_) => None,
        }
    }
}

impl Place<Offset> {
    /// The place with the line it lies on, the first where its file has no text.
    fn lined(self, texts: &BTreeMap<PathBuf, String>) -> Place {
        let text = texts.get(&self.file);
        let before = text.and_then(|text| text.get(..self.at.0));
        Place {
            at: Line(before.map_or(1, |before| before.matches('\n').count() + 1)),
            file: self.file,
            dir: self.dir,
            path: self.path,
        }
    }
}

impl Setter<Offset> {
    fn lined(self, texts: &BTreeMap<PathBuf, String>) -> Setter<Line> {
        match self {
            Self::Project(place) => Setter::Project(place.map(|place| place.lined(texts))),
            Self::Registry => Setter::Registry,
            Self::Through => Setter::Through,
            Self::Unregistered => Setter::Unregistered,
            Self::File => Setter::File,
        }
    }
}

impl Proposed<Offset> {
    fn lined(self, texts: &BTreeMap<PathBuf, String>) -> Proposed<Line> {
        match self {
            Self::Value { value, place } => Proposed::Value {
                value,
                place: place.map(|place| place.lined(texts)),
            },
            Self::Input => Proposed::Input,
            Self::None => Proposed::None,
            Self::Unknown => Proposed::Unknown,
        }
    }
}

impl Part<Offset> {
    /// The files its places lie in.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &Path> {
        let set_at = match &self.setter {
            Some(Setter::Project(place)) => place.as_ref(),
            Some(Setter::Registry | Setter::Through | Setter::Unregistered | Setter::File)
            | None => None,
        };
        let default_at = match &self.proposed {
            Proposed::Value { place, .. } => place.as_ref(),
            Proposed::Input | Proposed::None | Proposed::Unknown => None,
        };
        let places = set_at.into_iter().chain(default_at);
        places.map(|place| place.file.as_path())
    }

    /// The part with the lines its places lie on, counted in the `texts` of their files.
    pub(crate) fn lined(self, texts: &BTreeMap<PathBuf, String>) -> Part {
        Part {
            subject: self.subject,
            standing: self.standing,
            acquired: self.acquired,
            hold: self.hold,
            lineage: self.lineage,
            setter: self.setter.map(|setter| setter.lined(texts)),
            proposed: self.proposed.lined(texts),
        }
    }
}

impl Trace<Offset> {
    /// The files the places it names lie in.
    pub fn sources(&self) -> impl Iterator<Item = &Path> {
        self.parts.iter().flat_map(Part::sources)
    }

    /// The trace with the lines its places lie on, counted in the `texts` of their files.
    #[must_use]
    pub fn lined(self, texts: &BTreeMap<PathBuf, String>) -> Trace {
        let parts = self.parts.into_iter();
        Trace {
            address: self.address,
            parts: parts.map(|part| part.lined(texts)).collect(),
            created: self.created,
            unevaluated: self.unevaluated,
        }
    }
}

/// Reads the parts of the values gens declares and records, against the last state and one
/// declaration, none where the project does not evaluate.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'a> {
    declaration: Option<&'a Declaration>,
    state: &'a State,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(declaration: Option<&'a Declaration>, state: &'a State) -> Self {
        Self { declaration, state }
    }

    /// The part of a unit the sync changes, if it does, with what the file holds there.
    pub(crate) fn unit(
        &self,
        file: &ProjectFile,
        unit: &UnitPath,
        change: Option<&UnitChange>,
        held: Option<&Value>,
    ) -> Part<Offset> {
        let claimed = self
            .declaration
            .and_then(|declaration| declaration.values(file));
        let claim = claimed.and_then(|claimed| claimed.claim(unit));
        let written = self.state.values(file);
        let format = target::format(claimed, written).map_or(Format::Json, DataFormat::meros);
        let entry = written.and_then(|written| {
            let text = unit.to_string();
            written
                .record
                .entries
                .iter()
                .find(|(key, _)| key.as_str() == text)
                .map(|(_, entry)| entry)
        });
        let next = claim.map(|claim| match unit {
            UnitPath::Element { literal, .. } => literal.clone(),
            UnitPath::Declared(_) => shown(&claim.declared.value, format),
        });
        let standing = match (self.declaration, change) {
            (None, change) => recorded_standing(change, entry),
            (Some(_), Some(change)) => changed_standing(change),
            (Some(_), None) => standing(entry, claim.is_some()),
        };
        let gone = matches!(
            standing,
            Standing::Dropped | Standing::Released | Standing::Added
        );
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
        let lineage = claim.map(Claim::lineage).or_else(|| written?.lineage(unit));
        let (setter, proposed) = if let Some(claim) = claim {
            let value = match unit {
                UnitPath::Element { .. } => None,
                UnitPath::Declared(_) => Some(&claim.declared.value),
            };
            let proposed = self.proposed(&claim.setting, value);
            (Some(self.setter(&claim.setting)), proposed)
        } else {
            let setter = match &lineage {
                Some(lineage) => Some(recorded_setter(lineage.source)),
                None => (standing == Standing::Added).then_some(Setter::File),
            };
            (setter, Proposed::Unknown)
        };
        let acquired = written
            .and_then(|written| written.units.get(unit))
            .map_or(Acquired::Wrote, |written| written.acquired);
        let drops_declared = matches!(unit, UnitPath::Declared(UnitSite::Listed(_)))
            && claim
                .zip(held)
                .is_some_and(|(claim, held)| !reaches(&claim.declared.value, held));
        Part {
            subject: Subject::Unit(UnitValue {
                unit: unit.clone(),
                held: held.map(|held| shown(held, format)),
                next: next.filter(|_| !gone),
                drops_declared,
            }),
            standing,
            acquired,
            hold: keeping,
            lineage,
            setter,
            proposed,
        }
    }

    /// The part of a file written whole, where its plan leaves it.
    pub(crate) fn whole(&self, planned: &PlannedText) -> Part<Offset> {
        let file = &planned.file;
        let declared = self
            .declaration
            .and_then(|declaration| declaration.whole(file));
        let written = self.state.whole(file);
        let change = planned.decision.change();
        let as_written = written.is_some_and(|written| planned.read == Some(written.kept.hash()));
        let standing = match (change, written) {
            (Some(change), _) if self.declaration.is_some() => text_standing(change),
            (_, Some(written)) if matches!(written.kept, Kept::Seeded(_)) && !as_written => {
                Standing::Seeded
            }
            (_, Some(written)) if matches!(written.kept, Kept::Merged(_)) && !as_written => {
                Standing::Merged
            }
            (None, Some(_)) | (Some(TextChange::Removed), _) => Standing::Written,
            (None, None) => Standing::Declared,
            (Some(_), _) => Standing::Edited,
        };
        let lineage = declared
            .map(ClaimedText::lineage)
            .or_else(|| Some(written?.lineage()));
        let (setter, proposed, hold) = if let Some(claimed) = declared {
            let setter = self.setter(&claimed.setting);
            let hold = match written.map(|written| &written.kept) {
                _ if claimed.text.policy == Policy::CreateOnly => Hold::Scaffold,
                Some(Kept::Merged(_)) => Hold::Merged,
                Some(Kept::Written(_) | Kept::Adopted(_) | Kept::Seeded(_)) | None => Hold::Kept,
            };
            let proposed = self.proposed(&claimed.setting, None);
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
            subject: Subject::File,
            standing,
            acquired,
            hold,
            lineage,
            setter,
            proposed,
        }
    }

    /// Who set a declared value: the project at its own place, when it has one outside every
    /// package.
    fn setter(&self, setting: &Setting) -> Setter<Offset> {
        match setting {
            Setting::Registry { .. } => Setter::Registry,
            Setting::Unregistered => Setter::Unregistered,
            Setting::Project { at: Some(at), .. } => Setter::Project(self.place(at)),
            Setting::Project { at: None, .. } => Setter::Through,
        }
    }

    /// What the registries' entries alone write, shown for a value that is no list element:
    /// `declared`, where the project did not set it.
    fn proposed(&self, setting: &Setting, declared: Option<&Value>) -> Proposed<Offset> {
        let value = match setting {
            Setting::Registry { .. } => declared,
            Setting::Project { default, .. } => match default {
                Proposal::Value { value, .. } => declared.and(Some(value)),
                Proposal::Text { .. } => None,
                Proposal::Input => return Proposed::Input,
                Proposal::Nothing => return Proposed::None,
            },
            Setting::Unregistered => return Proposed::Unknown,
        };
        Proposed::Value {
            value: value.map(|value| shown(value, Format::Json)),
            place: setting.default_at().and_then(|at| self.place(at)),
        }
    }

    fn place(&self, at: &Definition) -> Option<Place<Offset>> {
        let (dir, path) = self.declaration?.places.shown(&at.file);
        Some(Place {
            file: at.file.clone(),
            dir: dir.map(str::to_owned),
            path,
            at: Offset(at.span.start),
        })
    }
}

/// Whether a declared value is owned whole: a table, or a list not owned element by element.
fn frozen(value: &Value, claimed: Option<&ClaimedValues>, unit: &UnitPath) -> bool {
    let UnitPath::Declared(UnitSite::Value(unit)) = unit else {
        return false;
    };
    match value {
        Value::Map(_) => true,
        Value::List(_) => claimed
            .and_then(|claimed| claimed.containers.get(unit))
            .is_none_or(|container| *container != Container::Set),
        Value::String(_)
        | Value::Integer(_)
        | Value::BigInteger(_)
        | Value::Float(_)
        | Value::Boolean(_)
        | Value::Datetime(_)
        | Value::Null => false,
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

/// Where a unit the next sync leaves as it is stands.
fn standing(entry: Option<&Entry>, declared: bool) -> Standing {
    match entry {
        Some(Entry::Seeded { .. }) => Standing::Seeded,
        Some(Entry::Owned { .. }) => Standing::Written,
        None if declared => Standing::Declared,
        None => Standing::Added,
    }
}

/// Where a unit stands by the record alone: an empty declaration removes what still holds what
/// gens wrote and leaves the rest.
fn recorded_standing(change: Option<&UnitChange>, entry: Option<&Entry>) -> Standing {
    match (change, entry) {
        (_, Some(Entry::Seeded { .. })) => Standing::Seeded,
        (Some(UnitChange::Removed), _) => Standing::Written,
        (None, None) => Standing::Added,
        (Some(UnitChange::Conflict(UnitConflict::Deleted)), _) => Standing::Deleted,
        _ => Standing::Edited,
    }
}

fn changed_standing(change: &UnitChange) -> Standing {
    match change {
        UnitChange::Created => Standing::Absent,
        UnitChange::Replaced => Standing::Replaced,
        UnitChange::Removed => Standing::Dropped,
        UnitChange::Released => Standing::Released,
        UnitChange::Forced(cause) => Standing::Forced(sync::value_cause(*cause)),
        UnitChange::Conflict(conflict) => match conflict {
            UnitConflict::Edited => Standing::Edited,
            UnitConflict::Foreign => Standing::Foreign,
            UnitConflict::Deleted => Standing::Deleted,
            UnitConflict::Commented => {
                Standing::Blocked(sync::value_cause(ValueCause::InnerComment).to_owned())
            }
            UnitConflict::Duplicate => {
                Standing::Blocked("several entries share its key".to_owned())
            }
            UnitConflict::Misplaced => Standing::Blocked(
                "the file holds something of another kind there that gens did not write".to_owned(),
            ),
            UnitConflict::Unhashable => {
                Standing::Blocked("the current value has no canonical form".to_owned())
            }
            UnitConflict::Refused(reason) => Standing::Blocked(reason.clone()),
        },
    }
}

fn text_standing(change: TextChange) -> Standing {
    match change {
        TextChange::Wrote(Wrote::Created) => Standing::Absent,
        TextChange::Wrote(Wrote::Replaced) => Standing::Replaced,
        TextChange::Wrote(Wrote::Merged) => Standing::Merging,
        TextChange::Wrote(Wrote::Marked) | TextChange::Conflict(TextConflict::Overlapping) => {
            Standing::Overlapping
        }
        TextChange::Executable => Standing::Unexecutable,
        TextChange::Removed => Standing::Dropped,
        TextChange::Released => Standing::Released,
        TextChange::Conflict(TextConflict::Edited) => Standing::Edited,
        TextChange::Conflict(TextConflict::Foreign) => Standing::Foreign,
        TextChange::Conflict(TextConflict::Deleted) => Standing::Deleted,
        TextChange::Conflict(TextConflict::Unmergeable(reason)) => {
            Standing::Blocked(reason.to_owned())
        }
    }
}

fn recorded_setter<L>(source: Source) -> Setter<L> {
    match source {
        Source::Registry => Setter::Registry,
        Source::Project => Setter::Project(None),
        Source::Unregistered => Setter::Unregistered,
    }
}

/// A value as a file of `format` writes it, inline, cut after a screen's third.
fn shown(value: &Value, format: Format) -> String {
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

impl<'a> Tracing<'a> {
    /// The trace to make of an address in the project at `root`.
    ///
    /// # Errors
    ///
    /// Fails for a file gens writes nothing into, and for a unit of a file it writes whole.
    pub fn of(
        root: &Path,
        basis: &'a Basis<'a>,
        state: &'a State,
        address: &'a Address,
    ) -> Result<Self, TraceError> {
        let file = &address.file;
        let declared: Option<&ClaimedFile> = basis
            .declaration()
            .and_then(|declaration| declaration.file(file));
        let written: Option<&Written> = state.get(file);
        let traced = match WholeFile::of(file, declared, written) {
            Some(_) if address.extent != Extent::Whole => {
                return Err(TraceError::NotOwned(address.clone()));
            }
            Some(whole) => Traced::Whole(whole),
            None => target::target(root, file, declared, written)?
                .map(Traced::Values)
                .ok_or_else(|| TraceError::NothingWritten(file.clone()))?,
        };
        Ok(Self {
            address,
            basis,
            state,
            file: traced,
        })
    }

    /// Traces every value the address covers in the file, which the project `held` so, by the
    /// plan of the next sync, or by the record of the last when the project does not evaluate.
    ///
    /// # Errors
    ///
    /// Fails for an address that covers no value gens writes, and for a file that cannot be read
    /// as its format.
    pub fn trace(self, held: Option<HeldFile>) -> Result<Trace<Offset>, TraceError> {
        let Self {
            address,
            basis,
            state,
            file: traced,
        } = self;
        let declaration = basis.declaration();
        let reader = Reader::new(declaration, state);
        let recorded = state.values(&address.file);
        let parts = match traced {
            Traced::Whole(whole) => {
                let planned = match whole.decide(held, &Settle::Leave) {
                    TextStep::Decided(planned) => planned,
                    TextStep::Lost(lost) => lost.found(None),
                };
                vec![reader.whole(&planned)]
            }
            Traced::Values(target) => {
                let claimed = declaration.and_then(|declaration| declaration.values(&address.file));
                let bytes = held.map(|held| held.bytes);
                values(reader, address, target, claimed, recorded, bytes.as_deref())?
            }
        };
        if parts.is_empty() {
            return Err(TraceError::NotOwned(address.clone()));
        }
        Ok(Trace {
            address: address.clone(),
            parts,
            created: address.extent == Extent::Whole
                && recorded.is_some_and(|recorded| recorded.created),
            unevaluated: match basis {
                Basis::Evaluated(_) => None,
                Basis::Recorded(error) => Some(error.clone()),
            },
        })
    }
}

/// The parts of the values an address covers in a file holding `bytes`.
fn values(
    reader: Reader<'_>,
    address: &Address,
    target: Target,
    claimed: Option<&ClaimedValues>,
    last: Option<&WrittenValues>,
    bytes: Option<&[u8]>,
) -> Result<Vec<Part<Offset>>, SyncError> {
    let current = HeldValues::new(target.format, bytes);
    let snapshot = meros::read_bytes(vec![(target, bytes.map(<[u8]>::to_vec))])?;
    let plan = meros::plan(&snapshot, &Force::Off)?;
    let refused = match claimed {
        Some(claimed) => sync::refused(claimed, last, bytes)?,
        None => BTreeMap::new(),
    };
    let containers: Vec<UnitPath> = target::containers(claimed, last)
        .into_keys()
        .map(UnitPath::from)
        .collect();
    let mut parts = Vec::new();
    for planned in plan.targets() {
        for (unit, change) in sync::unit_changes(planned, &refused, last)? {
            let asked = match &address.extent {
                Extent::Whole => true,
                Extent::Unit(address) => address.covers(&unit),
            };
            if !asked {
                continue;
            }
            let held = current.at(&unit)?;
            let part = reader.unit(&address.file, &unit, change.as_ref(), held.as_ref());
            let inside = |container: &UnitPath| *container != unit && container.covers(&unit);
            if part.standing != Standing::Added || containers.iter().any(inside) {
                parts.push(part);
            }
        }
    }
    Ok(parts)
}

/// Where a value stands, as a color shows it.
#[derive(Clone, Copy)]
enum Tone {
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
enum Resolution {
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
enum Keep {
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

impl<L> Part<L> {
    /// How much of its file the part tells of.
    pub(crate) fn extent(&self) -> Extent {
        match &self.subject {
            Subject::File => Extent::Whole,
            Subject::Unit(value) => Extent::Unit(value.unit.clone()),
        }
    }

    /// The unit's value in the file, as the file writes it.
    pub(crate) fn held(&self) -> Option<&str> {
        match &self.subject {
            Subject::File => None,
            Subject::Unit(value) => value.held.as_deref(),
        }
    }

    /// The unit's value the next sync writes, as the file writes it.
    pub(crate) fn next(&self) -> Option<&str> {
        match &self.subject {
            Subject::File => None,
            Subject::Unit(value) => value.next.as_deref(),
        }
    }

    /// Where an override in `gens.ncl` can give the package the file's value.
    pub(crate) fn keepable(&self) -> Option<&Lineage> {
        let drops_declared = match &self.subject {
            Subject::File => false,
            Subject::Unit(value) => value.drops_declared,
        };
        self.lineage
            .as_ref()
            .filter(|lineage| lineage.keepable() && !drops_declared)
    }
}

impl Part {
    /// How the value's standing is settled, when it needs settling.
    fn resolution(&self) -> Option<Resolution> {
        Some(match self.standing {
            Standing::Declared => Resolution::Adopt,
            Standing::Deleted => Resolution::Restore,
            Standing::Overlapping => Resolution::Mark,
            Standing::Edited | Standing::Foreign => {
                let settle = match (&self.subject, &self.standing) {
                    (Subject::File, Standing::Edited) => Resolution::Merge,
                    (Subject::File | Subject::Unit(_), _) => Resolution::Choose,
                };
                settle(match (&self.setter, &self.lineage) {
                    _ if self.keepable().is_some() => Keep::Flag,
                    (Some(Setter::Registry), Some(lineage)) if lineage.reach == Reach::Computed => {
                        Keep::Derived(lineage.origin.to_string())
                    }
                    (Some(Setter::Project(Some(place))), _) => Keep::Change(place.clone()),
                    (Some(Setter::Through), _) => Keep::Inputs,
                    _ => Keep::Unreachable,
                })
            }
            Standing::Written
            | Standing::Seeded
            | Standing::Absent
            | Standing::Replaced
            | Standing::Dropped
            | Standing::Released
            | Standing::Unexecutable
            | Standing::Forced(_)
            | Standing::Merged
            | Standing::Merging
            | Standing::Blocked(_)
            | Standing::Added => return None,
        })
    }

    /// The resolution in full, for a trace and a hover.
    fn resolution_said(&self) -> Option<String> {
        Some(self.resolution()?.said(self.held(), self.next()))
    }

    /// The standing as words, with its tone.
    fn standing_said(&self) -> (Tone, String) {
        self.standing.said(self.held(), self.next(), self.acquired)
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
            parts.push(registry.registry.to_string());
            if let Some(commit) = &registry.commit {
                parts.push(commit.short().to_owned());
            }
        }
        if let Some(place) = place {
            match &place.dir {
                Some(dir)
                    if self
                        .registry()
                        .is_none_or(|registry| registry.registry.as_str() != dir) =>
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
        let lineage = self.lineage.as_ref()?;
        let path = code(lineage.origin.path());
        let path = match lineage.reach {
            Reach::Direct => path,
            Reach::Computed => format!("computed from {path}"),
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
    fn columns(&self, address: &Extent) -> (String, Cell) {
        let UnitValue { unit, held, .. } = match &self.subject {
            Subject::File => return (String::new(), Cell::Value(None)),
            Subject::Unit(value) => value,
        };
        let below = match address {
            Extent::Whole => unit.keys().to_string(),
            Extent::Unit(address) => unit.keys().below(address.keys()),
        };
        let cell = match unit {
            UnitPath::Element { literal, .. } => Cell::Element {
                literal: literal.clone(),
                present: held.is_some(),
            },
            UnitPath::Declared(_) => Cell::Value(held.clone()),
        };
        match unit {
            UnitPath::Declared(UnitSite::Listed(listed)) => (below + &listed.selector(), cell),
            UnitPath::Declared(UnitSite::Value(_)) | UnitPath::Element { .. } => (below, cell),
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
    format!("{}:{}", place.path, place.at.0)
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

#[cfg(test)]
mod tests {
    use meros::Record;

    use crate::fixture::{declaration, file, text};
    use crate::origin::Origin;

    use super::*;

    #[test]
    fn a_file_gens_created_says_so_though_a_package_now_writes_it_whole() -> Result<(), TraceError>
    {
        let address = Address::whole(file("a.toml"));
        let declaration = declaration([("a.toml", text("x = 1\n", Policy::Enforce))]);
        let basis = Basis::Evaluated(&declaration);
        for created in [true, false] {
            let values = WrittenValues {
                format: DataFormat::Toml,
                record: Record::default(),
                units: BTreeMap::new(),
                registries: BTreeMap::new(),
                containers: BTreeMap::new(),
                created,
            };
            let state = State::from_iter([(file("a.toml"), Written::Values(values))]);
            let tracing = Tracing::of(Path::new("/project"), &basis, &state, &address)?;
            assert_eq!(tracing.trace(None)?.created, created);
        }
        Ok(())
    }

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
            at: Line(5),
        }
    }

    /// A value gens wrote from loqui's default at `path`, as `setter` set it.
    fn part(setter: Setter<Line>, proposed: Proposed<Line>, path: &str, reach: Reach) -> Part {
        Part {
            subject: Subject::File,
            standing: Standing::Written,
            acquired: Acquired::Wrote,
            hold: Some(Hold::Kept),
            lineage: Some(Lineage {
                origin: Origin::new("rust".into(), path.to_owned()),
                reach,
                registry: Some(Provenance {
                    registry: "loqui".into(),
                    commit: "613f0bbcd3a9".repeat(4)[..40].parse().ok(),
                }),
                source: Source::Registry,
            }),
            setter: Some(setter),
            proposed,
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
            at: Line(2),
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
        let max_width = "rust.format.max_width";
        for (setter, proposed) in cases {
            let part = part(setter, proposed, max_width, Reach::Direct);
            let said = part.setter_said(&plain).unwrap_or_default();
            let default = part
                .proposed_said(&|text| text.to_owned(), &plain)
                .unwrap_or_default();
            let _ = writeln!(page, "  {said} / {default}");
        }
        page.push_str("path\n");
        for (path, reach) in [
            (max_width, Reach::Direct),
            ("github.rulesets", Reach::Computed),
        ] {
            let part = part(Setter::Registry, Proposed::Unknown, path, reach);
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
