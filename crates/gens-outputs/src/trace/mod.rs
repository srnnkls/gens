//! The trace workflow: the values an address covers, each with what the file holds, who set it,
//! the registries' default and what the next sync writes.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write as _;

use gens_registries::FilePath;

use crate::address::{Address, Extent};
use crate::declaration::{ClaimedValues, Declaration};
use crate::file::{DataFormat, ProjectFile};
use crate::hash::TextHash;
use crate::held::{HeldFile, HeldValues};
use crate::json;
use crate::origin::{Lineage, Provenance, Reach, Source};
use crate::output::{Definition, Policy, Proposal, Setting};
use crate::places::Places;
use crate::plan::Planned;
use crate::state::{Acquired, Kept, State};
use crate::sync::{self, Settle, SyncError, UnitChange, UnitConflict};
use crate::target::{self, Target, Unwritable, ValuesFile};
use crate::text::{PlannedText, TextChange, TextConflict, TextStep, WholeFile, Wrote};
use crate::unit::{Container, Keys, Listed, UnitPath, UnitSite};
use crate::value::{HeldValue, Unfit, Value};

mod markdown;
mod terminal;

pub use markdown::markdown;
pub use terminal::Terminal;

/// What a trace reads: the project evaluated, or why it does not evaluate, which leaves the
/// record of the last sync.
#[derive(Debug)]
pub enum Basis {
    /// The project evaluated.
    Evaluated(Declaration),
    /// Why it does not evaluate.
    Recorded(String),
}

/// An address in a file gens writes, to trace.
#[derive(Debug)]
pub enum Tracing<'a> {
    /// In a file gens writes values into.
    Values(ValuesTracing<'a>),
    /// A file gens writes whole.
    Whole(TextTracing<'a>),
}

/// An address to trace by the plan of its file's values.
#[derive(Debug)]
pub struct ValuesTracing<'a> {
    asked: Asked<'a>,
    file: ValuesFile<'a>,
}

/// An address whose file is planned; it waits for the values the file holds.
#[derive(Debug)]
#[must_use]
pub struct PlannedTracing<'a> {
    tracing: ValuesTracing<'a>,
    planned: Planned,
}

/// Where a trace stands that knows the plan of its file.
#[derive(Debug)]
#[must_use]
pub enum TraceStep<'a> {
    /// Look up what the file holds.
    LookUp {
        /// The units.
        asked: sync::Asked,
        /// Takes the values.
        next: PlannedTracing<'a>,
    },
}

/// A file written whole, to trace by its text.
#[derive(Debug)]
pub struct TextTracing<'a> {
    asked: Asked<'a>,
    file: WholeFile<'a>,
}

/// The address to trace, and what gens knows of the project.
#[derive(Debug, Clone, Copy)]
struct Asked<'a> {
    address: &'a Address,
    basis: &'a Basis,
    state: &'a State,
}

/// What an address covers, with whether gens created the file, and why the next sync is unknown
/// when it is.
#[derive(Debug)]
pub struct Trace<L = Line> {
    address: Address,
    parts: Parts<L>,
    created: bool,
    unevaluated: Option<String>,
}

/// The units an address covers in a file gens writes values into, or a file it writes whole.
#[derive(Debug)]
enum Parts<L> {
    Units(Vec<UnitPart<L>>),
    File(Box<TextPart<L>>),
}

/// A unit: what the file holds and what the next sync writes, as the file writes them; where it
/// stands; how gens keeps it; where it comes from.
#[derive(Debug, Clone)]
pub(crate) struct UnitPart<L = Line> {
    unit: UnitPath,
    held: Option<String>,
    next: Option<String>,
    /// The file's table lacks a value the package declares in it, which no override takes away.
    drops_declared: bool,
    /// Why no package can declare what the file holds, if none can.
    undeclarable: Option<Unfit>,
    standing: Standing,
    acquired: Acquired,
    hold: Option<UnitHold>,
    known: Known<L>,
}

/// A file written whole: where it stands; how gens keeps it; where it comes from.
#[derive(Debug, Clone)]
pub(crate) struct TextPart<L = Line> {
    standing: TextStanding,
    acquired: Acquired,
    hold: TextHold,
    known: Known<L>,
}

/// Where a unit, or a file written whole, stands against what gens wrote and what the next sync
/// writes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    Written,
    Seeded,
    Declared,
    Absent,
    Replaced,
    Dropped,
    Released,
    Edited,
    Foreign,
    Deleted,
    Blocked(String),
}

/// Where a file written whole stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TextStanding {
    Shared(Standing),
    Unexecutable,
    Merged,
    Merging,
    Overlapping,
}

/// How gens keeps a unit: in sync, written once, or whole as one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitHold {
    Kept,
    Seeded,
    Frozen,
}

/// How gens keeps a file written whole: in sync, on its seed until the project edits it, or
/// merged with the project's edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextHold {
    Kept,
    Seeded,
    Merged,
}

/// What gens knows of where a value comes from.
#[derive(Debug, Clone)]
enum Known<L> {
    /// A package declares it.
    Declared(Lineage, Set<L>),
    /// The last sync's record names it.
    Recorded(Lineage),
    /// Neither does.
    Nothing,
}

/// Who set a declared value: a registry's entry; the project, at a place of its own, or through
/// the package; or nobody gens can name.
#[derive(Debug, Clone)]
enum Set<L> {
    Registry(Default<L>),
    Project {
        /// None where the package computes the value from others the project sets.
        at: Option<Place<L>>,
        alone: Alone<L>,
    },
    Unregistered,
}

/// What a registry's entry writes: the value, shown for a unit that is no list element, and
/// where.
#[derive(Debug, Clone)]
struct Default<L> {
    value: Option<String>,
    place: Option<Place<L>>,
}

/// What the registries' entries alone write for a value the project sets: a value; none, the
/// package reading an input the project sets; or none at all.
#[derive(Debug, Clone)]
enum Alone<L> {
    Default(Default<L>),
    Input,
    Nothing,
}

/// Where a value is written: the file, the package directory's name it lies in, none for the
/// project's own, the path below it, and where in the file.
#[derive(Debug, Clone)]
struct Place<L = Line> {
    file: FilePath,
    dir: Option<String>,
    path: String,
    at: L,
}

/// What the default line says of a package no registry provides.
const UNREGISTERED: &str = "none, no registry entry provides the package";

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

impl Basis {
    /// What the packages declare, where the project evaluates.
    #[must_use]
    pub fn declaration(&self) -> Option<&Declaration> {
        match self {
            Self::Evaluated(declaration) => Some(declaration),
            Self::Recorded(_) => None,
        }
    }
}

impl Place<Offset> {
    fn of(at: &Definition, places: &Places) -> Self {
        let (dir, path) = places.shown(&at.file);
        Self {
            file: at.file.clone(),
            dir: dir.map(str::to_owned),
            path,
            at: Offset(at.span.start),
        }
    }

    /// The place with the line it lies on, the first where its file has no text.
    fn lined(self, texts: &BTreeMap<FilePath, String>) -> Place {
        let text = texts.get(&self.file);
        let before = text.and_then(|text| text.get(..self.at.0));
        Place {
            at: Line(before.map_or(1, |before| before.split('\n').count())),
            file: self.file,
            dir: self.dir,
            path: self.path,
        }
    }
}

impl Default<Offset> {
    fn lined(self, texts: &BTreeMap<FilePath, String>) -> Default<Line> {
        Default {
            value: self.value,
            place: self.place.map(|place| place.lined(texts)),
        }
    }
}

impl Set<Offset> {
    fn places(&self) -> impl Iterator<Item = &Place<Offset>> {
        let (set_at, default) = match self {
            Self::Registry(default) => (None, Some(default)),
            Self::Project { at, alone } => (
                at.as_ref(),
                match alone {
                    Alone::Default(default) => Some(default),
                    Alone::Input | Alone::Nothing => None,
                },
            ),
            Self::Unregistered => (None, None),
        };
        let default_at = default.and_then(|default| default.place.as_ref());
        set_at.into_iter().chain(default_at)
    }

    fn lined(self, texts: &BTreeMap<FilePath, String>) -> Set<Line> {
        match self {
            Self::Registry(default) => Set::Registry(default.lined(texts)),
            Self::Project { at, alone } => Set::Project {
                at: at.map(|place| place.lined(texts)),
                alone: match alone {
                    Alone::Default(default) => Alone::Default(default.lined(texts)),
                    Alone::Input => Alone::Input,
                    Alone::Nothing => Alone::Nothing,
                },
            },
            Self::Unregistered => Set::Unregistered,
        }
    }
}

impl Known<Offset> {
    /// The files its places lie in.
    fn sources(&self) -> impl Iterator<Item = &FilePath> {
        let set = match self {
            Self::Declared(_, set) => Some(set),
            Self::Recorded(_) | Self::Nothing => None,
        };
        let places = set.into_iter().flat_map(Set::places);
        places.map(|place| &place.file)
    }

    fn lined(self, texts: &BTreeMap<FilePath, String>) -> Known<Line> {
        match self {
            Self::Declared(lineage, set) => Known::Declared(lineage, set.lined(texts)),
            Self::Recorded(lineage) => Known::Recorded(lineage),
            Self::Nothing => Known::Nothing,
        }
    }
}

impl UnitPart<Offset> {
    /// The files its places lie in.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &FilePath> {
        self.known.sources()
    }

    /// The part with the lines its places lie on, counted in the `texts` of their files.
    pub(crate) fn lined(self, texts: &BTreeMap<FilePath, String>) -> UnitPart {
        UnitPart {
            unit: self.unit,
            held: self.held,
            next: self.next,
            drops_declared: self.drops_declared,
            undeclarable: self.undeclarable,
            standing: self.standing,
            acquired: self.acquired,
            hold: self.hold,
            known: self.known.lined(texts),
        }
    }
}

impl TextPart<Offset> {
    /// The files its places lie in.
    pub(crate) fn sources(&self) -> impl Iterator<Item = &FilePath> {
        self.known.sources()
    }

    /// The part with the lines its places lie on, counted in the `texts` of their files.
    pub(crate) fn lined(self, texts: &BTreeMap<FilePath, String>) -> TextPart {
        TextPart {
            standing: self.standing,
            acquired: self.acquired,
            hold: self.hold,
            known: self.known.lined(texts),
        }
    }
}

impl Trace<Offset> {
    /// The files the places it names lie in.
    pub fn sources(&self) -> impl Iterator<Item = &FilePath> {
        let known: Vec<&Known<Offset>> = match &self.parts {
            Parts::Units(parts) => parts.iter().map(|part| &part.known).collect(),
            Parts::File(part) => vec![&part.known],
        };
        known.into_iter().flat_map(Known::sources)
    }

    /// The trace with the lines its places lie on, counted in the `texts` of their files.
    #[must_use]
    pub fn lined(self, texts: &BTreeMap<FilePath, String>) -> Trace {
        Trace {
            address: self.address,
            parts: match self.parts {
                Parts::Units(parts) => {
                    let parts = parts.into_iter();
                    Parts::Units(parts.map(|part| part.lined(texts)).collect())
                }
                Parts::File(part) => Parts::File(Box::new(part.lined(texts))),
            },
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
        planned: &Planned,
        unit: &UnitPath,
        change: Option<&UnitChange>,
        held: Option<&HeldValue>,
    ) -> UnitPart<Offset> {
        let file = &planned.file;
        let places = self.declaration.map(|declaration| &declaration.places);
        let claimed = self
            .declaration
            .and_then(|declaration| declaration.values(file));
        let claim = claimed.and_then(|claimed| claimed.claim(unit));
        let declared = claim.map(|claim| HeldValue::from(claim.value.clone()));
        let table = match unit {
            UnitPath::Declared(UnitSite::Listed(table)) => Some(table),
            UnitPath::Declared(UnitSite::Value(_) | UnitSite::Field(_))
            | UnitPath::Element { .. } => None,
        };
        let held = held.map(|held| table.map_or_else(|| held.clone(), Listed::identity));
        let held = held.as_ref();
        let written = self.state.values(file);
        let format = target::format(claimed, written).unwrap_or(DataFormat::Json);
        let last = written.and_then(|written| Some(written.units.get(unit)?.entry.policy));
        let left = planned.record.entries.get(&unit.into());
        let standing = match (self.declaration, change) {
            (None, Some(UnitChange::Released)) if table.and(held).is_some() => Standing::Written,
            (None, change) => recorded_standing(change, last, held),
            (Some(_), Some(change)) => changed_standing(change),
            (Some(_), None) => standing(left.map(|left| left.policy)),
        };
        let coming = declared.as_ref().filter(|_| !standing.gone());
        let next = coming.map(|declared| match unit {
            UnitPath::Element { literal, .. } => literal.clone(),
            UnitPath::Declared(_) => shown(declared, format),
        });
        let keeping = match claim.zip(declared.as_ref()) {
            Some((claim, declared)) => Some(if claim.policy == Policy::Seed {
                UnitHold::Seeded
            } else if frozen(declared, claimed, unit) {
                UnitHold::Frozen
            } else {
                UnitHold::Kept
            }),
            None => last.map(|last| match last {
                Policy::Seed => UnitHold::Seeded,
                Policy::Enforce => UnitHold::Kept,
            }),
        };
        let known = match places.zip(claim) {
            Some((places, claim)) => {
                let value = match unit {
                    UnitPath::Element { .. } => None,
                    UnitPath::Declared(_) => declared.as_ref(),
                };
                Known::Declared(claim.lineage(), set(&claim.setting, value, places))
            }
            None => written
                .and_then(|written| written.lineage(unit))
                .map_or(Known::Nothing, Known::Recorded),
        };
        let listed = match unit {
            UnitPath::Declared(UnitSite::Field(_)) => declared.as_ref().zip(held),
            UnitPath::Declared(UnitSite::Value(_) | UnitSite::Listed(_))
            | UnitPath::Element { .. } => None,
        };
        UnitPart {
            unit: unit.clone(),
            held: held.map(|held| shown(held, format)),
            next,
            drops_declared: listed.is_some_and(|(declared, held)| !reaches(declared, held)),
            undeclarable: held.and_then(|held| Value::try_from(held).err()),
            standing,
            acquired: written.map_or(Acquired::Wrote, |written| written.acquired(unit)),
            hold: keeping,
            known,
        }
    }

    /// The part of a file written whole, where its plan leaves it; none for one that no package
    /// declares and no sync recorded.
    pub(crate) fn whole(&self, planned: &PlannedText) -> Option<TextPart<Offset>> {
        let file = &planned.file;
        let written = self.state.whole(file);
        let kept = written.map(|written| &written.kept);
        let declared = self
            .declaration
            .and_then(|declaration| Some((declaration.whole(file)?, &declaration.places)));
        let (known, hold) = match (declared, written) {
            (Some((claimed, places)), _) => (
                Known::Declared(claimed.lineage(), set(&claimed.setting, None, places)),
                if claimed.text.policy == Policy::Seed {
                    TextHold::Seeded
                } else {
                    match kept {
                        Some(Kept::Merged(_)) => TextHold::Merged,
                        Some(Kept::Written(_) | Kept::Adopted(_) | Kept::Seeded(_)) | None => {
                            TextHold::Kept
                        }
                    }
                },
            ),
            (None, Some(written)) => (
                Known::Recorded(written.lineage()),
                match written.kept {
                    Kept::Seeded(_) => TextHold::Seeded,
                    Kept::Merged(_) => TextHold::Merged,
                    Kept::Written(_) | Kept::Adopted(_) => TextHold::Kept,
                },
            ),
            (None, None) => return None,
        };
        let standing = match planned.decision.change() {
            Some(change) if self.declaration.is_some() => text_standing(change),
            change => recorded_text_standing(change, kept, planned.read),
        };
        Some(TextPart {
            standing,
            acquired: match kept {
                Some(Kept::Adopted(_)) => Acquired::Adopted,
                Some(Kept::Written(_) | Kept::Seeded(_) | Kept::Merged(_)) | None => {
                    Acquired::Wrote
                }
            },
            hold,
            known,
        })
    }
}

/// Who set a value, and what the registries' entries alone write there. `declared` is none for a
/// list element and for a file written whole, whose default is a place without a value.
fn set(setting: &Setting, declared: Option<&HeldValue>, places: &Places) -> Set<Offset> {
    let place = |at: &Definition| Place::of(at, places);
    let default = |value: Option<&HeldValue>, at: Option<&Definition>| Default {
        value: value.map(|value| shown(value, DataFormat::Json)),
        place: at.map(place),
    };
    match setting {
        Setting::Registry { default: at, .. } => Set::Registry(default(declared, at.as_ref())),
        Setting::Project {
            at, default: alone, ..
        } => Set::Project {
            at: at.as_ref().map(place),
            alone: match alone {
                Proposal::Value { value, at } => {
                    Alone::Default(default(declared.and(Some(value)), at.as_ref()))
                }
                Proposal::Text { at } => Alone::Default(default(None, at.as_ref())),
                Proposal::Input => Alone::Input,
                Proposal::Nothing => Alone::Nothing,
            },
        },
        Setting::Unregistered => Set::Unregistered,
    }
}

/// Whether a declared value is owned whole: a table, or a list not owned element by element.
fn frozen(value: &HeldValue, claimed: Option<&ClaimedValues>, unit: &UnitPath) -> bool {
    let container = match unit {
        UnitPath::Declared(UnitSite::Value(unit)) => {
            claimed.and_then(|claimed| claimed.containers.get(unit))
        }
        UnitPath::Declared(UnitSite::Field(_)) => None,
        UnitPath::Declared(UnitSite::Listed(_)) | UnitPath::Element { .. } => return false,
    };
    match value {
        HeldValue::Table(_) => true,
        HeldValue::List(_) => container.is_none_or(|container| *container != Container::Set),
        HeldValue::Null
        | HeldValue::Boolean(_)
        | HeldValue::Integer(_)
        | HeldValue::LongInteger(_)
        | HeldValue::Float(_)
        | HeldValue::Text(_)
        | HeldValue::Date(_) => false,
    }
}

/// Whether an override can turn a declared value into `held`: it sets every value the package
/// declares, since Nickel merges records and takes no field away.
fn reaches(declared: &HeldValue, held: &HeldValue) -> bool {
    match (declared, held) {
        (HeldValue::Table(declared), HeldValue::Table(held)) => declared
            .iter()
            .all(|(key, value)| held.get(key).is_some_and(|held| reaches(value, held))),
        (HeldValue::Table(_), _) => false,
        _ => true,
    }
}

/// Where a unit the next sync leaves as it is stands, by how the sync records it.
fn standing(recorded: Option<Policy>) -> Standing {
    match recorded {
        Some(Policy::Seed) => Standing::Seeded,
        Some(Policy::Enforce) => Standing::Written,
        None => Standing::Declared,
    }
}

/// Where a unit stands by the record alone: an empty declaration removes what still holds what
/// gens wrote and leaves the rest, edited or deleted as the file `held` something there or not.
fn recorded_standing(
    change: Option<&UnitChange>,
    last: Option<Policy>,
    held: Option<&HeldValue>,
) -> Standing {
    match last {
        Some(Policy::Seed) => Standing::Seeded,
        Some(Policy::Enforce) | None => match change {
            Some(UnitChange::Removed) => Standing::Written,
            None
            | Some(
                UnitChange::Created
                | UnitChange::Replaced
                | UnitChange::Released
                | UnitChange::Conflict(_),
            ) => match held {
                Some(_) => Standing::Edited,
                None => Standing::Deleted,
            },
        },
    }
}

fn changed_standing(change: &UnitChange) -> Standing {
    match change {
        UnitChange::Created => Standing::Absent,
        UnitChange::Replaced => Standing::Replaced,
        UnitChange::Removed => Standing::Dropped,
        UnitChange::Released => Standing::Released,
        UnitChange::Conflict(conflict) => match conflict {
            UnitConflict::Edited => Standing::Edited,
            UnitConflict::Foreign => Standing::Foreign,
            UnitConflict::Deleted => Standing::Deleted,
            UnitConflict::Commented => Standing::Blocked("holds a comment".to_owned()),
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

/// Where a file written whole that no package changes stands: by its record, and by whether the
/// project `edited` it since.
fn recorded_text_standing(
    change: Option<TextChange>,
    kept: Option<&Kept>,
    read: Option<TextHash>,
) -> TextStanding {
    let edited = kept.is_none_or(|kept| read != Some(kept.hash()));
    let unchanged = match kept {
        Some(Kept::Seeded(_)) if edited => return TextStanding::Shared(Standing::Seeded),
        Some(Kept::Written(_) | Kept::Adopted(_) | Kept::Merged(_)) if read.is_none() => {
            return TextStanding::Shared(Standing::Deleted);
        }
        Some(Kept::Merged(_)) if edited => return TextStanding::Merged,
        Some(Kept::Written(_) | Kept::Adopted(_) | Kept::Seeded(_) | Kept::Merged(_)) => {
            Standing::Written
        }
        None => Standing::Declared,
    };
    TextStanding::Shared(match change {
        None => unchanged,
        Some(TextChange::Removed) => Standing::Written,
        Some(
            TextChange::Wrote(_)
            | TextChange::Executable
            | TextChange::Released
            | TextChange::Conflict(_),
        ) => Standing::Edited,
    })
}

fn text_standing(change: TextChange) -> TextStanding {
    TextStanding::Shared(match change {
        TextChange::Wrote(Wrote::Created) => Standing::Absent,
        TextChange::Wrote(Wrote::Replaced) => Standing::Replaced,
        TextChange::Wrote(Wrote::Merged) => return TextStanding::Merging,
        TextChange::Wrote(Wrote::Marked) | TextChange::Conflict(TextConflict::Overlapping) => {
            return TextStanding::Overlapping;
        }
        TextChange::Executable => return TextStanding::Unexecutable,
        TextChange::Removed => Standing::Dropped,
        TextChange::Released => Standing::Released,
        TextChange::Conflict(TextConflict::Edited) => Standing::Edited,
        TextChange::Conflict(TextConflict::Foreign) => Standing::Foreign,
        TextChange::Conflict(TextConflict::Deleted) => Standing::Deleted,
        TextChange::Conflict(TextConflict::Unmergeable(reason)) => {
            Standing::Blocked(reason.to_owned())
        }
    })
}

/// A value as a file of `format` writes it, inline, cut after a screen's third.
fn shown(value: &HeldValue, format: DataFormat) -> String {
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

fn inline(value: &HeldValue, format: DataFormat, into: &mut String) {
    match value {
        HeldValue::Table(members) => {
            let toml = format == DataFormat::Toml;
            into.push_str(if toml { "{ " } else { "{" });
            for (index, (key, member)) in members.iter().enumerate() {
                if index > 0 {
                    into.push_str(", ");
                }
                if toml {
                    let _ = write!(into, "{} = ", Keys::top(key));
                } else {
                    into.push_str(&json::quoted(key));
                    into.push_str(": ");
                }
                inline(member, format, into);
            }
            into.push_str(if toml { " }" } else { "}" });
        }
        HeldValue::List(elements) => {
            into.push('[');
            for (index, element) in elements.iter().enumerate() {
                if index > 0 {
                    into.push_str(", ");
                }
                inline(element, format, into);
            }
            into.push(']');
        }
        HeldValue::Text(text) => into.push_str(&json::quoted(text)),
        HeldValue::Integer(integer) => {
            let _ = write!(into, "{integer}");
        }
        HeldValue::LongInteger(digits) => into.push_str(digits),
        HeldValue::Float(float) => {
            let _ = write!(into, "{float:?}");
        }
        HeldValue::Boolean(boolean) => {
            let _ = write!(into, "{boolean}");
        }
        HeldValue::Date(date) => into.push_str(date),
        HeldValue::Null => into.push_str("null"),
    }
}

impl<'a> Tracing<'a> {
    /// The trace to make of an address.
    ///
    /// # Errors
    ///
    /// Fails for a file gens writes nothing into, and for a unit of a file it writes whole.
    pub fn of(
        basis: &'a Basis,
        state: &'a State,
        address: &'a Address,
    ) -> Result<Self, TraceError> {
        let file = &address.file;
        let declaration = basis.declaration();
        let declared = declaration.and_then(|declaration| declaration.file(file));
        let written = state.get(file);
        let asked = Asked {
            address,
            basis,
            state,
        };
        if let Some(file) = WholeFile::of(file, declared, written) {
            return if address.extent == Extent::Whole {
                Ok(Self::Whole(TextTracing { asked, file }))
            } else {
                Err(TraceError::NotOwned(address.clone()))
            };
        }
        let values = ValuesFile::of(file, declared, written);
        values
            .map(|file| Self::Values(ValuesTracing { asked, file }))
            .ok_or_else(|| TraceError::NothingWritten(file.clone()))
    }
}

impl<'a> ValuesTracing<'a> {
    /// The values to plan in the file.
    ///
    /// # Errors
    ///
    /// Fails for a value declared there that no package can declare.
    pub fn target(&self) -> Result<Target, Unwritable> {
        self.file.target()
    }

    /// Goes on once the file is `planned`.
    pub fn planned(self, planned: Planned) -> TraceStep<'a> {
        TraceStep::LookUp {
            asked: sync::Asked {
                file: planned.file.clone(),
                format: planned.format,
                units: self.asked(&planned),
            },
            next: PlannedTracing {
                tracing: self,
                planned,
            },
        }
    }

    /// The units whose values in the file the trace has to know, once the file is planned.
    fn asked(&self, planned: &Planned) -> BTreeSet<UnitPath> {
        let units = planned.outcomes.keys();
        let units = units.filter_map(|key| UnitPath::try_from(key).ok());
        let mut asked: BTreeSet<UnitPath> = units.filter(|unit| self.asked.covers(unit)).collect();
        asked.extend(self.file.claimed.map_or_default(sync::crowding));
        asked
    }
}

impl PlannedTracing<'_> {
    /// Traces every value the address covers by the plan of the next sync, or by the record of
    /// the last when the project does not evaluate.
    ///
    /// # Errors
    ///
    /// Fails for an address that covers no value gens writes.
    pub fn found(self, held: &HeldValues) -> Result<Trace<Offset>, TraceError> {
        let Self { tracing, planned } = self;
        let ValuesTracing { asked, file } = tracing;
        let ValuesFile { claimed, last, .. } = file;
        let refused = match claimed {
            Some(claimed) => sync::refused(claimed, last, held),
            None => BTreeMap::new(),
        };
        let reader = asked.reader();
        let units = sync::unit_changes(&planned, &refused)?.into_iter();
        let parts: Vec<UnitPart<Offset>> = units
            .filter(|(unit, _)| asked.covers(unit))
            .map(|(unit, change)| reader.unit(&planned, &unit, change.as_ref(), held.at(&unit)))
            .collect();
        if parts.is_empty() {
            return Err(TraceError::NotOwned(asked.address.clone()));
        }
        Ok(asked.trace(Parts::Units(parts)))
    }
}

impl TextTracing<'_> {
    /// Traces the file, which the project `held` so.
    ///
    /// # Errors
    ///
    /// Fails for a file that no package declares and no sync recorded.
    pub fn trace(self, held: Option<HeldFile>) -> Result<Trace<Offset>, TraceError> {
        let planned = match self.file.decide(held, &Settle::Leave) {
            TextStep::Decided { planned } => planned,
            TextStep::Find { next, .. } => next.found(None),
        };
        let part = self.asked.reader().whole(&planned);
        let part = part.ok_or(TraceError::NothingWritten(planned.file))?;
        Ok(self.asked.trace(Parts::File(Box::new(part))))
    }
}

impl<'a> Asked<'a> {
    fn covers(&self, unit: &UnitPath) -> bool {
        match &self.address.extent {
            Extent::Whole => true,
            Extent::Unit(asked) => asked.covers(unit),
        }
    }

    fn reader(&self) -> Reader<'a> {
        Reader::new(self.basis.declaration(), self.state)
    }

    fn trace(&self, parts: Parts<Offset>) -> Trace<Offset> {
        let recorded = self.state.values(&self.address.file);
        Trace {
            address: self.address.clone(),
            parts,
            created: self.address.extent == Extent::Whole
                && recorded.is_some_and(|recorded| recorded.created),
            unevaluated: match self.basis {
                Basis::Evaluated(_) => None,
                Basis::Recorded(error) => Some(error.clone()),
            },
        }
    }
}

/// Where a value stands, as a color shows it.
#[derive(Clone, Copy)]
enum Tone {
    Settled,
    Pending,
    Conflict,
    Quiet,
}

/// What a phrase calls the package's value where it has none to show.
const PACKAGE: &str = "the package's version";

fn acquired_said(came: Acquired) -> &'static str {
    match came {
        Acquired::Wrote => "wrote",
        Acquired::Adopted => "adopted",
    }
}

impl Standing {
    /// What the standing says, with what the file holds and what gens writes there; the same
    /// words in a trace, a hover and a sync's report line.
    fn said(&self, held: Option<&str>, next: Option<&str>, came: Acquired) -> (Tone, String) {
        let next = next.unwrap_or(PACKAGE);
        let wrote = acquired_said(came);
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
        }
    }

    /// How the standing is settled, when it needs settling, where the file's value can be kept
    /// so.
    fn resolution(&self, keep: Keep) -> Option<Resolution> {
        match self {
            Self::Declared => Some(Resolution::Adopt),
            Self::Deleted => Some(Resolution::Restore),
            Self::Edited | Self::Foreign => Some(Resolution::Choose(keep)),
            Self::Written
            | Self::Seeded
            | Self::Absent
            | Self::Replaced
            | Self::Dropped
            | Self::Released
            | Self::Blocked(_) => None,
        }
    }

    /// Whether a unit goes, or stays without gens.
    fn gone(&self) -> bool {
        match self {
            Self::Dropped | Self::Released => true,
            Self::Written
            | Self::Seeded
            | Self::Declared
            | Self::Absent
            | Self::Replaced
            | Self::Edited
            | Self::Foreign
            | Self::Deleted
            | Self::Blocked(_) => false,
        }
    }
}

impl TextStanding {
    fn said(&self, came: Acquired) -> (Tone, String) {
        match self {
            Self::Shared(standing) => standing.said(None, None, came),
            Self::Unexecutable => (
                Tone::Pending,
                format!(
                    "as gens {} it, but not executable; gens sets its execute bits",
                    acquired_said(came)
                ),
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
/// values the package computes it from; not from `gens.ncl` at all; or not in Nickel.
#[derive(Debug, Clone)]
enum Keep {
    Flag,
    Change(Place),
    Derived(String),
    Inputs,
    Unreachable,
    Undeclarable(Unfit),
}

impl Resolution {
    /// The resolution in full, naming the values and the commands.
    fn said(&self, held: Option<&str>, next: Option<&str>) -> String {
        let held = held.unwrap_or("the file's version");
        let next = next.unwrap_or(PACKAGE);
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
            Self::Choose(Keep::Undeclarable(why)) => {
                format!("gens.ncl cannot keep {held}, since {why}; {replace}")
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
            Self::Choose(Keep::Inputs | Keep::Unreachable | Keep::Undeclarable(_)) => {
                "--replace replaces it".to_owned()
            }
        }
    }
}

impl UnitHold {
    fn said(self) -> &'static str {
        match self {
            Self::Kept => "kept in sync",
            Self::Seeded => "seeded once",
            Self::Frozen => "frozen as one value",
        }
    }
}

impl TextHold {
    fn said(self) -> &'static str {
        match self {
            Self::Kept => "kept in sync",
            Self::Seeded => "seeded, gens's until the project edits it",
            Self::Merged => "merged with the project's edits",
        }
    }
}

impl<L> Known<L> {
    fn lineage(&self) -> Option<&Lineage> {
        match self {
            Self::Declared(lineage, _) | Self::Recorded(lineage) => Some(lineage),
            Self::Nothing => None,
        }
    }

    /// Where an override in `gens.ncl` can give the package the file's value.
    fn keepable(&self) -> Option<&Lineage> {
        self.lineage().filter(|lineage| lineage.keepable())
    }
}

impl Known<Line> {
    /// How the file's value can be kept, but for one an override reaches.
    fn keep(&self) -> Keep {
        match self {
            Self::Declared(lineage, Set::Registry(_)) => match lineage.reach {
                Reach::Computed => Keep::Derived(lineage.origin.to_string()),
                Reach::Direct => Keep::Unreachable,
            },
            Self::Declared(
                _,
                Set::Project {
                    at: Some(place), ..
                },
            ) => Keep::Change(place.clone()),
            Self::Declared(_, Set::Project { at: None, .. }) => Keep::Inputs,
            Self::Declared(_, Set::Unregistered) | Self::Recorded(_) | Self::Nothing => {
                Keep::Unreachable
            }
        }
    }

    fn registry(&self) -> Option<&Provenance> {
        self.lineage()?.registry.as_ref()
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
                Some(_) | None => parts.push(link(place)),
            }
        }
        parts.join(" ")
    }

    /// The default line: the registries' value and where they write it.
    fn default_said(
        &self,
        code: &dyn Fn(&str) -> String,
        link: &dyn Fn(&Place) -> String,
    ) -> Option<String> {
        Some(match self {
            Self::Declared(
                _,
                Set::Registry(default)
                | Set::Project {
                    alone: Alone::Default(default),
                    ..
                },
            ) => {
                let at = self.default_at(default.place.as_ref(), link);
                match &default.value {
                    Some(value) if at.is_empty() => code(value),
                    Some(value) => format!("{}, {at}", code(value)),
                    None => at,
                }
            }
            Self::Declared(
                _,
                Set::Project {
                    alone: Alone::Input,
                    ..
                },
            ) => {
                let at = self.default_at(None, link);
                if at.is_empty() {
                    "none, an input the project sets".to_owned()
                } else {
                    format!("none, an input the project sets; {at}")
                }
            }
            Self::Declared(
                _,
                Set::Project {
                    alone: Alone::Nothing,
                    ..
                },
            ) => "none, the project adds it".to_owned(),
            Self::Declared(_, Set::Unregistered) => UNREGISTERED.to_owned(),
            Self::Recorded(lineage) => match lineage.source {
                Source::Unregistered => UNREGISTERED.to_owned(),
                Source::Registry | Source::Project => return None,
            },
            Self::Nothing => return None,
        })
    }

    /// Who set the value, as a phrase after the value.
    fn setter_said(&self, link: &dyn Fn(&Place) -> String) -> Option<String> {
        let source = match self {
            Self::Declared(
                _,
                Set::Project {
                    at: Some(place), ..
                },
            ) => return Some(format!("set in {}", link(place))),
            Self::Declared(_, Set::Project { at: None, .. }) => {
                return Some("set through the package, from values the project sets".to_owned());
            }
            Self::Declared(_, Set::Registry(_)) => Source::Registry,
            Self::Declared(_, Set::Unregistered) => Source::Unregistered,
            Self::Recorded(lineage) => lineage.source,
            Self::Nothing => return None,
        };
        Some(match source {
            Source::Registry => {
                let registry = self
                    .registry()
                    .map_or("the registry", |registry| registry.registry.as_str());
                format!("{registry} default")
            }
            Source::Project => "set in gens.ncl".to_owned(),
            Source::Unregistered => "from no registry entry".to_owned(),
        })
    }

    /// Who set the value, as a row of a trace over several values says it: a registry's default
    /// with where it is written.
    fn row_said(&self, link: &dyn Fn(&Place) -> String) -> Option<String> {
        match self {
            Self::Declared(
                _,
                Set::Registry(Default {
                    place: Some(place), ..
                }),
            ) => Some(format!("default, {}", self.default_at(Some(place), link))),
            Self::Declared(
                _,
                Set::Registry(Default { place: None, .. })
                | Set::Project { .. }
                | Set::Unregistered,
            )
            | Self::Recorded(_)
            | Self::Nothing => self.setter_said(link),
        }
    }

    /// The Nickel path to override the value at, with how gens keeps it.
    fn path_said(&self, hold: Option<&str>, code: &dyn Fn(&str) -> String) -> Option<String> {
        let lineage = self.lineage()?;
        let path = code(lineage.origin.path());
        let path = match lineage.reach {
            Reach::Direct => path,
            Reach::Computed => format!("computed from {path}"),
        };
        Some(match hold {
            Some(hold) => format!("{path}, {hold}"),
            None => path,
        })
    }
}

/// What a trace of one value says, for the lines the terminal and a hover make of it.
struct Facts<'p> {
    standing: (Tone, String),
    known: &'p Known<Line>,
    hold: Option<&'static str>,
    resolution: Option<String>,
}

impl<L> UnitPart<L> {
    /// The unit.
    pub(crate) fn unit(&self) -> &UnitPath {
        &self.unit
    }

    /// The unit's value in the file, as the file writes it.
    pub(crate) fn held(&self) -> Option<&str> {
        self.held.as_deref()
    }

    /// The unit's value the next sync writes, as the file writes it.
    pub(crate) fn next(&self) -> Option<&str> {
        self.next.as_deref()
    }

    /// Where an override in `gens.ncl` can give the package the file's value.
    pub(crate) fn keepable(&self) -> Option<&Lineage> {
        let settable = !self.drops_declared && self.undeclarable.is_none();
        self.known.keepable().filter(|_| settable)
    }
}

impl UnitPart {
    /// How the unit's standing is settled, when it needs settling.
    fn resolution(&self) -> Option<Resolution> {
        let keep = match (self.keepable(), self.undeclarable) {
            (Some(_), _) => Keep::Flag,
            (None, Some(why)) => Keep::Undeclarable(why),
            (None, None) => self.known.keep(),
        };
        self.standing.resolution(keep)
    }

    /// The resolution in full, for a trace and a hover.
    fn resolution_said(&self) -> Option<String> {
        Some(self.resolution()?.said(self.held(), self.next()))
    }

    /// The standing as words, with its tone.
    fn standing_said(&self) -> (Tone, String) {
        self.standing.said(self.held(), self.next(), self.acquired)
    }

    fn facts(&self) -> Facts<'_> {
        Facts {
            standing: self.standing_said(),
            known: &self.known,
            hold: self.hold.map(UnitHold::said),
            resolution: self.resolution_said(),
        }
    }

    /// The standing and the flags that settle it, as a sync's report line says them.
    pub(crate) fn conflict_said(&self) -> (String, Option<String>) {
        let (_, said) = self.standing_said();
        (said, self.resolution().map(|resolution| resolution.flags()))
    }

    /// Who set the value, for a sync's report line.
    pub(crate) fn said_briefly(&self) -> Option<String> {
        self.known.setter_said(&plain)
    }

    /// The unit's key below an address and what the file holds there: a list element by its
    /// value, and whether the file holds it.
    fn columns(&self, address: &Extent) -> (String, Cell) {
        let Self { unit, held, .. } = self;
        let below = match address {
            Extent::Whole => unit.keys().to_string(),
            Extent::Unit(address) => unit.keys().below(address.keys()),
        };
        match unit {
            UnitPath::Element { literal, .. } => (
                below,
                Cell::Element {
                    literal: literal.clone(),
                    present: held.is_some(),
                },
            ),
            UnitPath::Declared(UnitSite::Value(_)) => (below, Cell::Value(held.clone())),
            UnitPath::Declared(UnitSite::Listed(listed)) => (
                format!("{below}{}", listed.selector()),
                Cell::Value(held.clone()),
            ),
            UnitPath::Declared(UnitSite::Field(field)) => (
                format!("{below}{}", field.selector()),
                Cell::Value(held.clone()),
            ),
        }
    }
}

impl<L> TextPart<L> {
    /// Where an override in `gens.ncl` can give the package the file's text.
    pub(crate) fn keepable(&self) -> Option<&Lineage> {
        self.known.keepable()
    }
}

impl TextPart {
    /// How the file's standing is settled, when it needs settling.
    fn resolution(&self) -> Option<Resolution> {
        let keep = match self.keepable() {
            Some(_) => Keep::Flag,
            None => self.known.keep(),
        };
        match &self.standing {
            TextStanding::Shared(Standing::Edited) => Some(Resolution::Merge(keep)),
            TextStanding::Shared(standing) => standing.resolution(keep),
            TextStanding::Overlapping => Some(Resolution::Mark),
            TextStanding::Unexecutable | TextStanding::Merged | TextStanding::Merging => None,
        }
    }

    fn facts(&self) -> Facts<'_> {
        Facts {
            standing: self.standing.said(self.acquired),
            known: &self.known,
            hold: Some(self.hold.said()),
            resolution: self
                .resolution()
                .map(|resolution| resolution.said(None, None)),
        }
    }

    /// The standing and the flags that settle it, as a sync's report line says them.
    pub(crate) fn conflict_said(&self) -> (String, Option<String>) {
        let (_, said) = self.standing.said(self.acquired);
        (said, self.resolution().map(|resolution| resolution.flags()))
    }

    /// Who set the text, for a sync's report line.
    pub(crate) fn said_briefly(&self) -> Option<String> {
        self.known.setter_said(&plain)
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

/// How gens came to hold units that all stand where it wrote or adopted them, as a header names
/// it; none when one stands elsewhere.
fn settled_said(parts: &[UnitPart]) -> Option<String> {
    if parts.iter().any(|part| part.standing != Standing::Written) {
        return None;
    }
    let came = |acquired| parts.iter().any(|part| part.acquired == acquired);
    let how = match (came(Acquired::Wrote), came(Acquired::Adopted)) {
        (true, true) => "wrote or adopted",
        (false, true) => "adopted",
        (true | false, false) => "wrote",
    };
    let them = if parts.len() == 1 { "it" } else { "them" };
    Some(format!("as gens {how} {them}"))
}

impl Trace {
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
    use alloc::collections::BTreeSet;

    use crate::fixture::{declaration, file, source, text};
    use crate::origin::Origin;
    use crate::state::{Written, WrittenValues};

    use super::*;

    #[test]
    fn a_file_gens_created_says_so_though_a_package_now_writes_it_whole() -> Result<(), TraceError>
    {
        let address = Address::whole(file("a.toml"));
        let declaration = declaration([("a.toml", text("x = 1\n", Policy::Enforce))]);
        let basis = Basis::Evaluated(declaration);
        for created in [true, false] {
            let values = WrittenValues {
                format: DataFormat::Toml,
                units: BTreeMap::new(),
                comments: BTreeMap::new(),
                made: BTreeSet::new(),
                registries: BTreeMap::new(),
                created,
            };
            let state = State::from_iter([(file("a.toml"), Written::Values(values))]);
            let Tracing::Whole(tracing) = Tracing::of(&basis, &state, &address)? else {
                return Err(TraceError::NothingWritten(address.file));
            };
            assert_eq!(tracing.trace(None)?.created, created);
        }
        Ok(())
    }

    #[test]
    fn values_show_inline_as_their_file_writes_them() {
        let table = HeldValue::Table(BTreeMap::from([("a-b".to_owned(), HeldValue::Integer(1))]));
        assert_eq!(shown(&table, DataFormat::Toml), "{ a-b = 1 }");
        assert_eq!(shown(&table, DataFormat::Json), r#"{"a-b": 1}"#);
        let long = HeldValue::Text("x".repeat(60));
        let cut = shown(&long, DataFormat::Toml);
        assert_eq!(cut.chars().count(), 40);
        assert!(cut.ends_with('…'));
    }

    const HELD: Option<&str> = Some("120");
    const NEXT: Option<&str> = Some("100");

    fn place() -> Place {
        Place {
            file: source("/project/gens.ncl"),
            dir: None,
            path: "gens.ncl".to_owned(),
            at: Line(5),
        }
    }

    /// A value of loqui's at `path`, set by `source`.
    fn lineage(path: &str, reach: Reach, source: Source) -> Lineage {
        Lineage {
            origin: Origin::new("rust".into(), path.to_owned()),
            reach,
            registry: Some(Provenance {
                registry: "loqui".into(),
                commit: "613f0bbcd3a9".repeat(4)[..40].parse().ok(),
            }),
            source,
        }
    }

    fn standings(page: &mut String) {
        let mut said = |name: String, said: &dyn Fn(Acquired) -> (Tone, String)| {
            let (_, wrote) = said(Acquired::Wrote);
            let (_, adopted) = said(Acquired::Adopted);
            let _ = if wrote == adopted {
                writeln!(page, "  {name}: {wrote}")
            } else {
                writeln!(page, "  {name}: {wrote} | adopted: {adopted}")
            };
        };
        for standing in [
            Standing::Written,
            Standing::Seeded,
            Standing::Declared,
            Standing::Absent,
            Standing::Replaced,
            Standing::Dropped,
            Standing::Released,
            Standing::Edited,
            Standing::Foreign,
            Standing::Deleted,
            Standing::Blocked("the member sets lints of its own".to_owned()),
        ] {
            said(format!("{standing:?}"), &|came| {
                standing.said(HELD, NEXT, came)
            });
        }
        for standing in [
            TextStanding::Shared(Standing::Edited),
            TextStanding::Unexecutable,
            TextStanding::Merged,
            TextStanding::Merging,
            TextStanding::Overlapping,
        ] {
            said(format!("a file, {standing:?}"), &|came| standing.said(came));
        }
    }

    fn holds(page: &mut String) {
        page.push_str("keeping\n");
        for hold in [UnitHold::Kept, UnitHold::Seeded, UnitHold::Frozen] {
            let _ = writeln!(page, "  a unit, {hold:?}: {}", hold.said());
        }
        for hold in [TextHold::Kept, TextHold::Seeded, TextHold::Merged] {
            let _ = writeln!(page, "  a file, {hold:?}: {}", hold.said());
        }
    }

    fn setters(page: &mut String) {
        page.push_str("who set it / the default\n");
        let max_width = "rust.format.max_width";
        let by = |source| lineage(max_width, Reach::Direct, source);
        let default = Default {
            value: Some("100".to_owned()),
            place: Some(Place {
                file: source("/store/rust/rustfmt.toml"),
                dir: Some("loqui".to_owned()),
                path: "rust/rustfmt.toml".to_owned(),
                at: Line(2),
            }),
        };
        let project = |at, alone| {
            let set = Set::Project { at, alone };
            Known::Declared(by(Source::Project), set)
        };
        for known in [
            Known::Declared(by(Source::Registry), Set::Registry(default.clone())),
            project(Some(place()), Alone::Input),
            project(Some(place()), Alone::Nothing),
            project(None, Alone::Default(default)),
            Known::Declared(by(Source::Unregistered), Set::Unregistered),
            Known::Recorded(by(Source::Registry)),
            Known::Recorded(by(Source::Project)),
            Known::Recorded(by(Source::Unregistered)),
            Known::Nothing,
        ] {
            let said = known.setter_said(&plain).unwrap_or_default();
            let default = known
                .default_said(&|text| text.to_owned(), &plain)
                .unwrap_or_default();
            let _ = writeln!(page, "  {said} / {default}");
        }
        page.push_str("path\n");
        for (path, reach) in [
            (max_width, Reach::Direct),
            ("github.rulesets", Reach::Computed),
        ] {
            let known = Known::Recorded(lineage(path, reach, Source::Registry));
            let said = known
                .path_said(Some(UnitHold::Kept.said()), &|text| text.to_owned())
                .unwrap_or_default();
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
            Resolution::Choose(Keep::Undeclarable(Unfit::Date)),
            Resolution::Choose(Keep::Undeclarable(Unfit::LargeInteger)),
            Resolution::Choose(Keep::Undeclarable(Unfit::NotFinite)),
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
        let mut page = "standing\n".to_owned();
        standings(&mut page);
        holds(&mut page);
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
  Edited: edited to 120 since gens wrote it; gens would write 100 | adopted: edited to 120 since gens adopted it; gens would write 100
  Foreign: 120 set outside gens; gens would write 100
  Deleted: deleted since gens wrote it; gens would write 100 | adopted: deleted since gens adopted it; gens would write 100
  Blocked("the member sets lints of its own"): the member sets lints of its own
  a file, Shared(Edited): edited since gens wrote it; gens would write the package's version | adopted: edited since gens adopted it; gens would write the package's version
  a file, Unexecutable: as gens wrote it, but not executable; gens sets its execute bits | adopted: as gens adopted it, but not executable; gens sets its execute bits
  a file, Merged: the project's edits, merged with what gens writes
  a file, Merging: edited by the project; gens merges what the package changes into it
  a file, Overlapping: the package changes lines the project edited
keeping
  a unit, Kept: kept in sync
  a unit, Seeded: seeded once
  a unit, Frozen: frozen as one value
  a file, Kept: kept in sync
  a file, Seeded: seeded, gens's until the project edits it
  a file, Merged: merged with the project's edits
who set it / the default
  loqui default / 100, loqui 613f0bb rust/rustfmt.toml:2
  set in gens.ncl:5 / none, an input the project sets; loqui 613f0bb
  set in gens.ncl:5 / none, the project adds it
  set through the package, from values the project sets / 100, loqui 613f0bb rust/rustfmt.toml:2
  from no registry entry / none, no registry entry provides the package
  loqui default / 
  set in gens.ncl / 
  from no registry entry / none, no registry entry provides the package
   / 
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
  gens.ncl cannot keep 120, since Nickel has no dates; to write 100, run gens sync --replace
  --replace replaces it
  gens.ncl cannot keep 120, since gens writes no integer beyond 2^53; to write 100, run gens sync --replace
  --replace replaces it
  gens.ncl cannot keep 120, since gens writes neither NaN nor an infinity; to write 100, run gens sync --replace
  --replace replaces it
  to merge what the package changes into it, run gens sync --merge; to keep 120, run gens sync --keep; to write 100, run gens sync --replace
  --merge merges it, --keep keeps it, --replace replaces it
  to mark both versions in the file, run gens sync --merge; to write 100, run gens sync --replace
  --merge marks both versions in it, --replace replaces it
"#;
}
