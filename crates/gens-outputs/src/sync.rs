//! The sync workflow: declaration, last state and what the project's files hold in, the changes
//! to the project and the state they leave out.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use gens_registries::FilePath;

use crate::address::{Address, Extent};
use crate::declaration::{Claim, ClaimedValues, Declaration};
use crate::file::{DataFormat, ProjectFile};
use crate::held::HeldValues;
use crate::origin::Lineage;
use crate::output::{Holds, Policy};
use crate::plan::{Cause, Outcome, Planned};
use crate::record::{Record, UnitKey};
use crate::state::{Acquired, State, Whence, Written, WrittenUnit, WrittenValues};
use crate::taking::{TakeStep, Taken};
use crate::target::{self, Target, Unwritable, ValuesFile};
use crate::text::{PlannedText, TextChange, TextConflict, WholeFile, Wrote};
use crate::trace::{Line, Offset, Reader, TextPart, UnitPart};
use crate::unit::{Keys, MalformedUnit, UnitPath};
use crate::value::HeldValue;

/// How a sync settles the values the files hold that gens did not write, or lack though it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settle {
    /// Leaves each as it is.
    Leave,
    /// Records as gens's those the package declares the same.
    Adopt,
    /// Records each as gens's and writes the package's value.
    Replace,
    /// Leaves values, and merges what the package changes into an edited file written whole.
    Merge,
    /// Adopts, and also records those `gens.ncl` was set to keep.
    Keep(BTreeSet<Address>),
}

impl Settle {
    /// Whether the sync records a unit, or a file written whole, as gens's, given whether the
    /// file holds the value the package declares there.
    pub(crate) fn takes(&self, address: &Address, agrees: bool) -> bool {
        match self {
            Self::Leave | Self::Merge => false,
            Self::Adopt => agrees,
            Self::Replace => true,
            Self::Keep(kept) => agrees || kept.contains(address),
        }
    }
}

/// Why a sync or a trace comes to no result.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// An output now writes a file whole that gens wrote values into: the release of the values
    /// and the text would write one file in one sync.
    #[error("{0}: switches from values to a whole file; sync once without it first")]
    Switched(ProjectFile),
    /// The plan names something gens writes no value at.
    #[error(transparent)]
    Unit(#[from] MalformedUnit),
}

/// One sync: what the packages declare, what gens wrote last, and how it settles conflicts.
#[derive(Debug, Clone, Copy)]
pub struct Sync<'a> {
    declaration: &'a Declaration,
    state: &'a State,
    settle: &'a Settle,
}

/// What a sync found in the project's files.
#[derive(Debug)]
pub struct Found {
    /// The plans of the files values are written into.
    pub planned: Vec<Planned>,
    /// The plans of the files written whole.
    pub texts: Vec<PlannedText>,
    /// The values taken before the plan.
    pub taken: Vec<Taken>,
    /// The files values are written into whose path names nothing, no link either.
    pub absent: BTreeSet<ProjectFile>,
}

/// Units of a file whose values there are to be looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The file.
    pub file: ProjectFile,
    /// How it is written.
    pub format: DataFormat,
    /// The units.
    pub units: BTreeSet<UnitPath>,
}

/// A sync whose files are planned; it waits for the values they hold.
#[derive(Debug)]
#[must_use]
pub struct LookingUp<'a> {
    sync: Sync<'a>,
    found: Found,
}

/// Where a sync stands that knows its plans.
#[derive(Debug)]
#[must_use]
pub enum SyncStep<'a> {
    /// Look up what these files hold.
    LookUp {
        /// The units.
        asked: Vec<Asked>,
        /// Takes the values.
        next: LookingUp<'a>,
    },
    /// A value or a file is left as it is though gens would write it, so nothing is written. What
    /// `--keep` set in `gens.ncl` is recorded nevertheless.
    Conflicted {
        /// Every change, those left among them.
        changes: Vec<Change<Offset>>,
        /// The state to record.
        recorded: Option<State>,
    },
    /// Every change can be made.
    Ready {
        /// The changes, none where the files hold what the packages declare.
        changes: Vec<Change<Offset>>,
        /// What makes them.
        writes: Box<Writes<'a>>,
    },
}

/// What a sync writes, and what records it.
#[derive(Debug)]
pub struct Writes<'a> {
    /// The files written whole.
    pub texts: Vec<PlannedText>,
    /// What records them and the values.
    pub records: Records<'a>,
}

/// What records a sync's writes.
#[derive(Debug)]
pub struct Records<'a> {
    sync: Sync<'a>,
    untouched: Untouched,
    absent: BTreeSet<ProjectFile>,
    values: BTreeSet<ProjectFile>,
    texts: BTreeSet<ProjectFile>,
}

/// What a sync wrote: the files that hold what was planned, those that needed no write among
/// them, and why it stopped before the others.
#[derive(Debug, Default)]
pub struct Carried {
    /// The records of the files holding values.
    pub values: BTreeMap<ProjectFile, Record>,
    /// The files written whole.
    pub texts: Vec<PlannedText>,
    /// Why it stopped.
    pub stopped: Option<Stop>,
}

/// How a sync ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// Everything is written, and this is the state to record.
    Done(State),
    /// Some files are not written; those that are leave a state to record, unless it is the one
    /// before.
    Stopped {
        /// Why.
        stop: Stop,
        /// The state.
        recorded: Option<State>,
    },
}

/// Why a sync stopped before it wrote every file: the one it could not write, and the reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {why}")]
pub struct Stop {
    file: ProjectFile,
    why: String,
}

impl Stop {
    /// Stops at a file for a reason.
    pub fn at(file: ProjectFile, why: &impl ToString) -> Self {
        let why = why.to_string();
        Self { file, why }
    }

    /// Stops at a file that holds something else than the plan read.
    #[must_use]
    pub fn changed(file: ProjectFile) -> Self {
        Self::at(file, &"changed while gens was syncing")
    }
}

/// A unit, or a file written whole, that the sync changes or cannot change, with its values and
/// where they come from.
#[derive(Debug, Clone)]
pub struct Change<L = Line> {
    file: ProjectFile,
    changed: Changed<L>,
}

/// What a sync does to a unit or a file written whole.
#[derive(Debug, Clone)]
enum Changed<L> {
    Unit(UnitChange, UnitPart<L>),
    Whole(TextChange, TextPart<L>),
}

/// What a sync does to a unit, when it does anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnitChange {
    /// Written where the file lacked it.
    Created,
    /// Written over what gens wrote last.
    Replaced,
    /// Removed, since no output writes it any more.
    Removed,
    /// Left to the project, since no output writes it any more.
    Released,
    /// Left as it is.
    Conflict(UnitConflict),
}

/// Why a sync leaves a unit as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnitConflict {
    /// Edited since gens wrote it.
    Edited,
    /// Set outside gens.
    Foreign,
    /// Deleted since gens wrote it.
    Deleted,
    /// Holds a comment a write would lose.
    Commented,
    /// Several entries of the file share its key.
    Duplicate,
    /// Lies where the file holds something of another kind.
    Misplaced,
    /// Holds a value without a canonical form.
    Unhashable,
    /// Refused by a layout, for the reason it gives.
    Refused(String),
}

impl UnitChange {
    /// What a plan's outcome does to a unit, `recorded` when gens wrote it last.
    fn of(outcome: &Outcome, recorded: bool) -> Option<Self> {
        Some(match outcome {
            Outcome::Unchanged => return None,
            Outcome::Created => Self::Created,
            Outcome::Replaced => Self::Replaced,
            Outcome::Removed => Self::Removed,
            Outcome::Released => Self::Released,
            Outcome::Conflict(conflict) => Self::Conflict(match conflict.cause {
                Cause::Another if recorded => UnitConflict::Edited,
                Cause::Another => UnitConflict::Foreign,
                Cause::Gone => UnitConflict::Deleted,
                Cause::Commented => UnitConflict::Commented,
                Cause::Duplicate => UnitConflict::Duplicate,
                Cause::Misplaced => UnitConflict::Misplaced,
                Cause::Unhashable => UnitConflict::Unhashable,
            }),
        })
    }

    fn refused(reason: &str) -> Self {
        Self::Conflict(UnitConflict::Refused(reason.to_owned()))
    }

    /// Why the unit is left as it is, when it is.
    fn conflict(&self) -> Option<&UnitConflict> {
        match self {
            Self::Conflict(conflict) => Some(conflict),
            Self::Created | Self::Replaced | Self::Removed | Self::Released => None,
        }
    }

    /// Whether the file holds a value there that gens did not write, set before gens or edited
    /// since.
    fn finds_another(&self) -> bool {
        self.conflict().is_some_and(|conflict| match conflict {
            UnitConflict::Edited | UnitConflict::Foreign => true,
            UnitConflict::Deleted
            | UnitConflict::Commented
            | UnitConflict::Duplicate
            | UnitConflict::Misplaced
            | UnitConflict::Unhashable
            | UnitConflict::Refused(_) => false,
        })
    }
}

impl<'a> Sync<'a> {
    /// The sync of a project.
    ///
    /// # Errors
    ///
    /// Fails for a file an output now writes whole that gens wrote values into.
    pub fn new(
        declaration: &'a Declaration,
        state: &'a State,
        settle: &'a Settle,
    ) -> Result<Self, SyncError> {
        for (file, written) in state {
            let holds_values = match written {
                Written::Values(values) => !values.is_empty(),
                Written::Whole(_) => false,
            };
            if holds_values && declaration.whole(file).is_some() {
                return Err(SyncError::Switched(file.clone()));
            }
        }
        Ok(Self {
            declaration,
            state,
            settle,
        })
    }

    /// How it settles conflicts.
    #[must_use]
    pub fn settle(&self) -> &'a Settle {
        self.settle
    }

    /// The values to plan, per file, up to the first file that cannot hold what is declared for it,
    /// and that file.
    #[must_use]
    pub fn targets(&self) -> (Vec<Target>, Option<Unwritable>) {
        let mut targets = Vec::new();
        for file in self.files() {
            let (declared, written) = (self.declaration.file(file), self.state.get(file));
            let Some(values) = ValuesFile::of(file, declared, written) else {
                continue;
            };
            match values.target() {
                Ok(target) => targets.push(target),
                Err(refused) => return (targets, Some(refused)),
            }
        }
        (targets, None)
    }

    /// The files to write whole, and those last written whole.
    pub fn texts(&self) -> impl Iterator<Item = WholeFile<'a>> + use<'a> {
        let Self {
            declaration, state, ..
        } = *self;
        let files = self.files().into_iter();
        files.filter_map(|file| WholeFile::of(file, declaration.file(file), state.get(file)))
    }

    fn files(&self) -> BTreeSet<&'a ProjectFile> {
        let recorded = self.state.iter().map(|(file, _)| file);
        self.declaration.files().chain(recorded).collect()
    }

    /// Begins to record in a target as gens's what the project's flags take of the values its file
    /// holds, until that changes nothing any more: the sync then writes the package's values.
    pub fn take(&self, target: Target) -> TakeStep<'a> {
        let claimed = self.declaration.values(&target.file);
        TakeStep::first(target, claimed, self.settle)
    }

    /// Goes on with what it `found` in the project's files.
    ///
    /// # Errors
    ///
    /// Fails for a plan of something gens writes no value at.
    pub fn planned(self, found: Found) -> Result<SyncStep<'a>, SyncError> {
        let planned = found.planned.iter();
        let asked = planned.map(|planned| Asked {
            file: planned.file.clone(),
            format: planned.format,
            units: self.asked(planned),
        });
        let asked: Vec<Asked> = asked.filter(|asked| !asked.units.is_empty()).collect();
        let next = LookingUp { sync: self, found };
        if asked.is_empty() {
            next.found(&BTreeMap::new())
        } else {
            Ok(SyncStep::LookUp { asked, next })
        }
    }

    /// The units whose values in a file the sync has to know, once the file is planned: those it
    /// changes or a layout may refuse, and the tables that hold the latter.
    fn asked(&self, planned: &Planned) -> BTreeSet<UnitPath> {
        let outcomes = planned.outcomes.iter();
        let changed = outcomes.filter(|(_, outcome)| **outcome != Outcome::Unchanged);
        let mut asked: BTreeSet<UnitPath> = changed
            .filter_map(|(key, _)| UnitPath::try_from(key).ok())
            .collect();
        if let Some(claimed) = self.declaration.values(&planned.file) {
            asked.extend(claimed.refused.keys().cloned().map(UnitPath::from));
            asked.extend(crowding(claimed));
        }
        asked
    }

    /// What the sync comes to, given the values the files hold.
    fn decide(
        self,
        found: Found,
        held: &BTreeMap<ProjectFile, HeldValues>,
    ) -> Result<SyncStep<'a>, SyncError> {
        let Found {
            planned,
            texts,
            taken,
            absent,
        } = found;
        let changes = self.changes(&planned, &texts, held)?;
        let untouched = Untouched {
            unchanged: unchanged(&planned),
            taken,
        };
        if changes.iter().any(Change::left) {
            let recorded = match self.settle {
                Settle::Keep(_) => Some(self.kept(&untouched, texts)?),
                Settle::Leave | Settle::Adopt | Settle::Replace | Settle::Merge => None,
            };
            return Ok(SyncStep::Conflicted { changes, recorded });
        }
        let records = Records {
            sync: self,
            untouched,
            absent,
            values: planned.into_iter().map(|planned| planned.file).collect(),
            texts: texts.iter().map(|planned| planned.file.clone()).collect(),
        };
        let writes = Box::new(Writes { texts, records });
        Ok(SyncStep::Ready { changes, writes })
    }

    /// Every unit and whole file the plans do not leave unchanged, and every unit a layout
    /// refuses, with what its file holds before the sync, file by file.
    fn changes(
        &self,
        planned: &[Planned],
        texts: &[PlannedText],
        held: &BTreeMap<ProjectFile, HeldValues>,
    ) -> Result<Vec<Change<Offset>>, SyncError> {
        let reader = Reader::new(Some(self.declaration), self.state);
        let mut changes = Vec::new();
        for planned in planned {
            let file = &planned.file;
            let nothing = HeldValues::default();
            let held = held.get(file).unwrap_or(&nothing);
            let (claimed, last) = (self.declaration.values(file), self.state.values(file));
            let mut refused = match claimed {
                Some(claimed) => refused(claimed, last, held)?,
                None => BTreeMap::new(),
            };
            let outcomes = unit_changes(planned, &refused, last)?;
            for (unit, _) in &outcomes {
                refused.remove(unit);
            }
            let moved = outcomes
                .into_iter()
                .filter_map(|(unit, change)| Some((unit, change?)));
            let refused = refused
                .into_iter()
                .map(|(unit, reason)| (unit, UnitChange::refused(reason)));
            changes.extend(moved.chain(refused).map(|(unit, change)| {
                let part = reader.unit(file, &unit, Some(&change), held.at(&unit));
                Change {
                    file: file.clone(),
                    changed: Changed::Unit(change, part),
                }
            }));
        }
        changes.extend(texts.iter().filter_map(|planned| {
            Some(Change {
                changed: Changed::Whole(planned.decision.change()?, reader.whole(planned)?),
                file: planned.file.clone(),
            })
        }));
        changes.sort_by(|change, other| change.file.cmp(&other.file));
        Ok(changes)
    }

    /// The state once it records what `--keep` set in `gens.ncl`: each value and whole file it
    /// takes whose file holds already what gens would write.
    fn kept(&self, untouched: &Untouched, texts: Vec<PlannedText>) -> Result<State, SyncError> {
        let mut state = self.state.clone();
        for Taken { file, record } in &untouched.taken {
            let mut record = record.clone();
            record.entries.retain(|key, _| untouched.takes(file, key));
            record.comments.retain(|key, _| untouched.takes(file, key));
            if let Some(kept) = self.written(file, record, false, untouched)? {
                state.absorb(file.clone(), kept);
            }
        }
        for planned in texts {
            let recorded = self.state.whole(&planned.file);
            if let Some(text) = planned.decision.written()
                && planned.read == Some(text.kept.hash())
                && recorded.is_none_or(|recorded| recorded.kept.hash() != text.kept.hash())
            {
                state.insert(planned.file, Written::Whole(text));
            }
        }
        Ok(state)
    }

    /// What gens has written into a file once it records `record`, none where no unit is
    /// left; the units adopted as the file held them and left so since stay marked.
    fn written(
        &self,
        file: &ProjectFile,
        record: Record,
        created: bool,
        untouched: &Untouched,
    ) -> Result<Option<WrittenValues>, SyncError> {
        let (declared, last) = (self.declaration.values(file), self.state.values(file));
        let Some(format) = target::format(declared, last).filter(|_| !record.entries.is_empty())
        else {
            return Ok(None);
        };
        let adopted: Vec<&UnitPath> = last
            .into_iter()
            .flat_map(|last| &last.units)
            .filter(|(_, written)| written.acquired() == Acquired::Adopted)
            .map(|(unit, _)| unit)
            .collect();
        let mut units = BTreeMap::new();
        let mut registries = BTreeMap::new();
        for (key, entry) in record.entries {
            let unit = UnitPath::try_from(&key)?;
            let from = match lineage(&unit, declared, last) {
                Some(lineage) => {
                    if let Some(registry) = lineage.registry {
                        registries.insert(lineage.origin.package().clone(), registry);
                    }
                    let owned = entry.policy == Policy::Enforce;
                    Whence::Recorded {
                        origin: lineage.origin,
                        source: lineage.source,
                        acquired: if owned && untouched.adopts(file, &key, &unit, &adopted) {
                            Acquired::Adopted
                        } else {
                            Acquired::Wrote
                        },
                    }
                }
                None => Whence::Unrecorded,
            };
            units.insert(unit, WrittenUnit { entry, from });
        }
        Ok(Some(WrittenValues {
            format,
            units,
            unaddressed: BTreeMap::new(),
            comments: record.comments,
            made: record.made,
            registries,
            containers: target::containers(declared, last),
            created,
        }))
    }
}

impl<'a> LookingUp<'a> {
    /// What the sync comes to, given the values the files `held` of those asked about.
    ///
    /// # Errors
    ///
    /// Fails for a plan of something gens writes no value at.
    pub fn found(
        self,
        held: &BTreeMap<ProjectFile, HeldValues>,
    ) -> Result<SyncStep<'a>, SyncError> {
        self.sync.decide(self.found, held)
    }
}

/// Each unit of a file's plan with what the sync does to it, if it does anything, where a layout
/// `refused` some and gens wrote what it did `last`.
pub(crate) fn unit_changes(
    planned: &Planned,
    refused: &BTreeMap<UnitPath, &str>,
    last: Option<&WrittenValues>,
) -> Result<Vec<(UnitPath, Option<UnitChange>)>, SyncError> {
    let outcomes = planned.outcomes.iter();
    outcomes
        .map(|(key, outcome)| {
            let unit = UnitPath::try_from(key)?;
            let recorded = last.is_some_and(|last| last.units.contains_key(&unit));
            let change = match refused.get(&unit) {
                Some(reason) => Some(UnitChange::refused(reason)),
                None => UnitChange::of(outcome, recorded),
            };
            Ok((unit, change))
        })
        .collect()
}

/// Where a unit comes from: the output declaring it now, else the one that wrote it.
fn lineage(
    unit: &UnitPath,
    declared: Option<&ClaimedValues>,
    last: Option<&WrittenValues>,
) -> Option<Lineage> {
    let declared = declared.and_then(|declared| declared.claim(unit));
    declared.map(Claim::lineage).or_else(|| last?.lineage(unit))
}

/// The units plans leave as the files hold them.
fn unchanged(planned: &[Planned]) -> BTreeSet<(ProjectFile, UnitKey)> {
    let units = planned.iter().flat_map(|planned| {
        let outcomes = planned.outcomes.iter();
        let left = outcomes.filter(|(_, outcome)| **outcome == Outcome::Unchanged);
        left.map(|(key, _)| (planned.file.clone(), key.clone()))
    });
    units.collect()
}

/// The tables whose values decide whether a layout refuses a unit in them.
#[must_use]
pub fn crowding(claimed: &ClaimedValues) -> BTreeSet<UnitPath> {
    let refused = claimed.refused.iter();
    refused
        .filter(|(_, refusal)| match refusal.holds {
            Holds::Always => false,
            Holds::WhileCrowded => true,
        })
        .filter_map(|(unit, _)| Some(unit.parent()?.into()))
        .collect()
}

/// The units a layout refuses to write now into a file, and why: a crowded refusal holds while
/// the table holding the unit, one of those `crowding`, holds a value gens did not write.
///
/// # Errors
///
/// Fails for a record of something gens writes no value at.
pub fn refused<'a>(
    claimed: &'a ClaimedValues,
    last: Option<&WrittenValues>,
    held: &HeldValues,
) -> Result<BTreeMap<UnitPath, &'a str>, SyncError> {
    let mut refused = BTreeMap::new();
    for (unit, refusal) in &claimed.refused {
        let holds = match refusal.holds {
            Holds::Always => true,
            Holds::WhileCrowded => crowded(held, unit, last)?,
        };
        if holds {
            refused.insert(unit.clone().into(), refusal.reason.as_str());
        }
    }
    Ok(refused)
}

/// Whether the table holding a unit holds a value besides it that gens did not write.
fn crowded(
    held: &HeldValues,
    unit: &Keys,
    last: Option<&WrittenValues>,
) -> Result<bool, SyncError> {
    let Some(parent) = unit.parent() else {
        return Ok(false);
    };
    let Some(table) = held.at(&parent.clone().into()) else {
        return Ok(false);
    };
    for key in last.into_iter().flat_map(|last| last.unaddressed.keys()) {
        UnitPath::try_from(key)?;
    }
    let written = |leaf: &UnitPath| {
        last.is_some_and(|last| last.units.keys().any(|written| written.covers(leaf)))
    };
    let mut leaves = Vec::new();
    leaves_of(parent, table, &mut leaves);
    Ok(leaves
        .into_iter()
        .filter(|leaf| leaf != unit)
        .map(UnitPath::from)
        .any(|leaf| !written(&leaf)))
}

/// The paths of a value's leaves: what is not a table.
fn leaves_of(path: Keys, value: &HeldValue, into: &mut Vec<Keys>) {
    if let HeldValue::Table(table) = value {
        for (key, value) in table {
            leaves_of(path.child(key), value, into);
        }
    } else {
        into.push(path);
    }
}

/// The units a sync leaves as the file holds them, and those it records for the project's flags.
#[derive(Debug)]
struct Untouched {
    unchanged: BTreeSet<(ProjectFile, UnitKey)>,
    taken: Vec<Taken>,
}

impl Untouched {
    fn leaves(&self, file: &ProjectFile, key: &UnitKey) -> bool {
        self.unchanged.contains(&(file.clone(), key.clone()))
    }

    fn taken(&self, file: &ProjectFile, key: &UnitKey) -> bool {
        let mut taken = self.taken.iter();
        taken.any(|taken| taken.file == *file && taken.record.entries.contains_key(key))
    }

    /// Whether the sync takes a unit for the project's flags and leaves it as the file holds it.
    fn takes(&self, file: &ProjectFile, key: &UnitKey) -> bool {
        self.leaves(file, key) && self.taken(file, key)
    }

    /// Whether gens holds a unit as the file held it: taken now, or lying in or around one
    /// `adopted` before.
    fn adopts(
        &self,
        file: &ProjectFile,
        key: &UnitKey,
        unit: &UnitPath,
        adopted: &[&UnitPath],
    ) -> bool {
        let before = |other: &&UnitPath| other.covers(unit) || unit.covers(other);
        self.leaves(file, key) && (self.taken(file, key) || adopted.iter().any(before))
    }
}

impl Records<'_> {
    /// The files gens created and no longer writes into, which go when nothing is left in them.
    #[must_use]
    pub fn emptied(&self, carried: &Carried) -> Vec<ProjectFile> {
        let values = carried.values.iter();
        values
            .filter(|(file, record)| record.entries.is_empty() && self.created(file))
            .map(|(file, _)| file.clone())
            .collect()
    }

    fn created(&self, file: &ProjectFile) -> bool {
        let last = self.sync.state.values(file);
        self.absent.contains(file) || last.is_some_and(|last| last.created)
    }

    /// How the sync ended. The files it wrote are recorded; each other file keeps its last
    /// record.
    ///
    /// # Errors
    ///
    /// Fails for a unit gens does not declare.
    pub fn ended(self, carried: Carried) -> Result<Ended, SyncError> {
        let Carried {
            values,
            texts,
            stopped,
        } = carried;
        let before = self.sync.state;
        let settled: BTreeSet<&ProjectFile> = texts.iter().map(|planned| &planned.file).collect();
        let unsettled: Vec<ProjectFile> = self
            .values
            .iter()
            .filter(|file| !values.contains_key(*file))
            .chain(self.texts.iter().filter(|file| !settled.contains(file)))
            .cloned()
            .collect();
        let mut state = State::default();
        for (file, record) in values {
            let created = self.created(&file);
            let written = self.sync.written(&file, record, created, &self.untouched)?;
            if let Some(written) = written {
                state.insert(file, Written::Values(written));
            }
        }
        for planned in texts {
            if let Some(text) = planned.decision.written() {
                state.insert(planned.file, Written::Whole(text));
            }
        }
        for file in &unsettled {
            state.revert(file, before);
        }
        Ok(match stopped {
            Some(stop) => Ended::Stopped {
                stop,
                recorded: (state != *before).then_some(state),
            },
            None => Ended::Done(state),
        })
    }
}

/// Whether a file holds nothing: no value, no comment.
#[must_use]
pub fn holds_nothing(bytes: &[u8]) -> bool {
    matches!(bytes.trim_ascii(), b"" | b"{}")
}

impl<L> Change<L> {
    fn address(&self) -> Address {
        Address {
            file: self.file.clone(),
            extent: match &self.changed {
                Changed::Unit(_, part) => Extent::Unit(part.unit().clone()),
                Changed::Whole(..) => Extent::Whole,
            },
        }
    }

    /// A unit, or a file written whole, holding a value gens did not write, set before gens or
    /// edited since, that `gens.ncl` can keep, with where the package defines it.
    pub fn keepable(&self) -> Option<(Address, &Lineage)> {
        let lineage = match &self.changed {
            Changed::Unit(change, part) => part.keepable().filter(|_| change.finds_another()),
            Changed::Whole(change, part) => part.keepable().filter(|_| change.finds_another()),
        };
        Some((self.address(), lineage?))
    }

    /// Whether the sync left the unit or file as it is.
    pub fn left(&self) -> bool {
        match &self.changed {
            Changed::Unit(change, _) => change.conflict().is_some(),
            Changed::Whole(change, _) => change.conflict().is_some(),
        }
    }

    /// Whether the sync left overlapping changes in the file to resolve.
    pub fn marked(&self) -> bool {
        match &self.changed {
            Changed::Unit(..) => false,
            Changed::Whole(change, _) => *change == TextChange::Wrote(Wrote::Marked),
        }
    }
}

impl Change<Offset> {
    /// The files the places it names lie in.
    pub fn sources(&self) -> impl Iterator<Item = &FilePath> {
        let (unit, whole) = match &self.changed {
            Changed::Unit(_, part) => (Some(part.sources()), None),
            Changed::Whole(_, part) => (None, Some(part.sources())),
        };
        unit.into_iter()
            .flatten()
            .chain(whole.into_iter().flatten())
    }

    /// The change with the lines its places lie on, counted in the `texts` of their files.
    #[must_use]
    pub fn lined(self, texts: &BTreeMap<FilePath, String>) -> Change {
        Change {
            file: self.file,
            changed: match self.changed {
                Changed::Unit(change, part) => Changed::Unit(change, part.lined(texts)),
                Changed::Whole(change, part) => Changed::Whole(change, part.lined(texts)),
            },
        }
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.address())?;
        let said = match &self.changed {
            Changed::Unit(_, part) => part.said_briefly(),
            Changed::Whole(_, part) => part.said_briefly(),
        };
        let by = said.map_or_else(String::new, |said| format!(", {said}"));
        match &self.changed {
            Changed::Unit(change, part) => match (change, part.held(), part.next()) {
                (UnitChange::Created, _, Some(next)) => write!(f, ": created {next}{by}"),
                (UnitChange::Created, _, None) => write!(f, ": created{by}"),
                (UnitChange::Replaced, Some(held), Some(next)) => {
                    write!(f, ": {held} → {next}{by}")
                }
                (UnitChange::Replaced, _, _) => write!(f, ": replaced{by}"),
                (UnitChange::Removed, Some(held), _) => write!(f, ": removed {held}{by}"),
                (UnitChange::Removed, None, _) => write!(f, ": removed{by}"),
                (UnitChange::Released, _, _) => write!(f, ": released to the project{by}"),
                (UnitChange::Conflict(conflict), _, _) => match conflict {
                    UnitConflict::Edited
                    | UnitConflict::Foreign
                    | UnitConflict::Deleted
                    | UnitConflict::Commented => left(f, part.conflict_said(), &by),
                    UnitConflict::Duplicate
                    | UnitConflict::Misplaced
                    | UnitConflict::Unhashable
                    | UnitConflict::Refused(_) => left(f, part.conflict_said(), ""),
                },
            },
            Changed::Whole(change, part) => match change {
                TextChange::Wrote(Wrote::Created) => write!(f, ": created{by}"),
                TextChange::Wrote(Wrote::Replaced) => write!(f, ": replaced{by}"),
                TextChange::Wrote(Wrote::Merged) => {
                    write!(f, ": merged with the project's edits{by}")
                }
                TextChange::Wrote(Wrote::Marked) => write!(
                    f,
                    ": merged with the project's edits, which overlap; resolve the marked lines{by}"
                ),
                TextChange::Executable => write!(f, ": made executable{by}"),
                TextChange::Removed => write!(f, ": removed{by}"),
                TextChange::Released => write!(f, ": released to the project{by}"),
                TextChange::Conflict(conflict) => match conflict {
                    TextConflict::Edited
                    | TextConflict::Foreign
                    | TextConflict::Deleted
                    | TextConflict::Overlapping => left(f, part.conflict_said(), &by),
                    TextConflict::Unmergeable(_) => left(f, part.conflict_said(), ""),
                },
            },
        }
    }
}

/// Says why a unit or a file is left as it is, who set it, and the flags that settle it.
fn left(
    f: &mut fmt::Formatter<'_>,
    (said, flags): (String, Option<String>),
    by: &str,
) -> fmt::Result {
    write!(f, ": conflict, {said}{by}")?;
    match flags {
        Some(flags) => write!(f, "; {flags}"),
        None => Ok(()),
    }
}
