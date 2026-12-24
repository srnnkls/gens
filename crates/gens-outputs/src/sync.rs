//! The sync workflow: declaration, last state and what the project's files hold in, the changes
//! to the project and the state they leave out.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use gens_registries::FilePath;
use meros::{
    AppliedTarget, ApplyError, Cause, Force, Outcome, Plan, Target, TargetPlan, ValueCause,
};

use crate::address::{Address, Extent};
use crate::declaration::{Claim, ClaimedValues, Declaration};
use crate::file::{FileError, ProjectFile};
use crate::held::HeldValues;
use crate::origin::Lineage;
use crate::output::{Holds, Policy};
use crate::record::{NotAKey, Record, UnitKey};
use crate::state::{Acquired, State, Whence, Written, WrittenUnit, WrittenValues};
use crate::target;
use crate::text::{PlannedText, TextChange, TextConflict, WholeFile, Wrote};
use crate::trace::{Line, Offset, Reader, TextPart, UnitPart};
use crate::unit::{Keys, MalformedUnit, UnitPath};
use crate::value::{HeldValue, Value};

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
    /// Adopts, and also records those `gens.ncl` was set to keep; none before it is.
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
    /// A planned file lies outside the project.
    #[error(transparent)]
    File(#[from] FileError),
    /// meros names a unit gens does not declare.
    #[error(transparent)]
    Unit(#[from] MalformedUnit),
    /// meros takes no value at a declared unit's keys.
    #[error(transparent)]
    Path(#[from] meros::PathError),
    /// gens and meros write an address in different forms.
    #[error(transparent)]
    Key(#[from] NotAKey),
    /// An output writes a value into a file that no package can declare.
    #[error("invalid declaration for {}", .0.display())]
    Undeclarable(PathBuf),
    /// A file cannot be read as its format, or its declaration is none.
    #[error(transparent)]
    Read(#[from] meros::ReadError),
    /// A file cannot be read as its format.
    #[error(transparent)]
    Format(#[from] meros::FormatError),
    /// A file cannot be edited.
    #[error(transparent)]
    Plan(#[from] meros::PlanError),
    /// A value the file holds cannot be recorded.
    #[error(transparent)]
    Adopt(#[from] meros::AdoptError),
    /// The plan of the values was refused, with nothing written.
    #[error(transparent)]
    Refused(ApplyError),
}

/// One sync: what the packages declare, what gens wrote last, and how it settles conflicts.
#[derive(Debug, Clone, Copy)]
pub struct Sync<'a> {
    root: &'a Path,
    declaration: &'a Declaration,
    state: &'a State,
    settle: &'a Settle,
}

/// The values of a file a sync records as gens's for the project's flags.
#[derive(Debug)]
pub struct Taken {
    file: ProjectFile,
    record: Record,
}

/// What a sync found in the project's files.
#[derive(Debug)]
pub struct Found {
    /// meros's plan of the values, made from the files.
    pub plan: Plan,
    /// The plans of the files written whole.
    pub texts: Vec<PlannedText>,
    /// The values taken before the plan.
    pub taken: Vec<Taken>,
    /// The files values are written into, with their bytes; those absent hold none.
    pub held: BTreeMap<ProjectFile, Vec<u8>>,
    /// The files values are written into whose path names nothing, no link either.
    pub absent: BTreeSet<ProjectFile>,
}

/// What a sync comes to.
#[derive(Debug)]
pub enum Decided<'a> {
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
    /// The values.
    pub plan: Plan,
    /// The files written whole.
    pub texts: Vec<PlannedText>,
    /// What records them.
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
    /// Written over what gens did not write.
    Forced(ValueCause),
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
            Outcome::Forced(cause) => Self::Forced(*cause),
            Outcome::Conflict(conflict) => Self::Conflict(match conflict.cause {
                Cause::Value(ValueCause::ForeignEdit) if recorded => UnitConflict::Edited,
                Cause::Value(ValueCause::ForeignEdit) => UnitConflict::Foreign,
                Cause::Value(ValueCause::ForeignDeletion) => UnitConflict::Deleted,
                Cause::Value(ValueCause::InnerComment) => UnitConflict::Commented,
                Cause::Duplicate => UnitConflict::Duplicate,
                Cause::ScalarParent | Cause::WrongContainerKind => UnitConflict::Misplaced,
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
            Self::Created | Self::Replaced | Self::Removed | Self::Released | Self::Forced(_) => {
                None
            }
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
    /// The sync of the project at `root`.
    ///
    /// # Errors
    ///
    /// Fails for a file an output now writes whole that gens wrote values into.
    pub fn new(
        root: &'a Path,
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
            root,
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

    /// The values to write, per file, for meros to read and plan, up to the first file a value is
    /// declared for that cannot be written, and that error.
    #[must_use]
    pub fn targets(&self) -> (Vec<Target>, Option<SyncError>) {
        let mut targets = Vec::new();
        for file in self.files() {
            let (declared, written) = (self.declaration.file(file), self.state.get(file));
            match target::target(self.root, file, declared, written) {
                Ok(target) => targets.extend(target),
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

    /// Records in a target as gens's what the project's flags take of the values its file, holding
    /// `bytes`, has at declared units, and forgets the recorded values they take that the project
    /// edited or deleted and that are no unit in the file now, until neither changes the plan: it
    /// then writes the package's values.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be read as its format.
    pub fn take(
        &self,
        mut target: Target,
        bytes: Option<&[u8]>,
    ) -> Result<(Target, Taken), SyncError> {
        let file = ProjectFile::within(self.root, &target.file)?;
        let mut anew = BTreeSet::new();
        while let Some(claimed) = self.declaration.values(&file) {
            let record = self.settled(&target, bytes, &file, claimed)?;
            if record == target.record {
                break;
            }
            let last = &target.record.entries;
            let changed = record
                .entries
                .iter()
                .filter(|(key, entry)| last.get(*key) != Some(*entry));
            anew.extend(changed.map(|(key, _)| key.clone()));
            target.record = record;
        }
        let mut record = target.record.clone();
        record.entries.retain(|key, _| anew.contains(key));
        record.comments.retain(|key, _| anew.contains(key));
        record.containers.clear();
        let record = record.try_into()?;
        Ok((target, Taken { file, record }))
    }

    /// The record of a target with each unit the flags take of those its plan finds in conflict,
    /// or unchanged and not gens's. Any other unit is gens's already or the project's, as an
    /// element it added to a list.
    fn settled(
        &self,
        target: &Target,
        bytes: Option<&[u8]>,
        file: &ProjectFile,
        claimed: &ClaimedValues,
    ) -> Result<meros::Record, SyncError> {
        let snapshot = meros::read_bytes(vec![(target.clone(), bytes.map(<[u8]>::to_vec))])?;
        let plan = meros::plan(&snapshot, &Force::Off)?;
        let open = |key: &meros::UnitKey| {
            plan.targets()
                .any(|planned| match planned.outcomes().get(key) {
                    Some(Outcome::Conflict(_)) => true,
                    Some(Outcome::Unchanged) => !planned.record().entries.contains_key(key),
                    Some(
                        Outcome::Created
                        | Outcome::Replaced
                        | Outcome::Removed
                        | Outcome::Released
                        | Outcome::Forced(_),
                    )
                    | None => false,
                })
        };
        let mut held = BTreeSet::new();
        let mut record = meros::adopt(&snapshot, &target.file, |key, value| {
            held.insert(key.clone());
            let unit = UnitPath::try_from(key).ok()?;
            let declared = claimed.claim(&unit)?.value.as_ref().ok()?;
            let agrees = agrees(declared, &unit, &value.clone().into());
            let address = Address::unit(file.clone(), unit);
            (open(key) && self.settle.takes(&address, agrees)).then_some(meros::Policy::Enforce)
        })?;
        for conflict in plan.conflicts() {
            let changed = matches!(
                conflict.cause,
                Cause::Value(ValueCause::ForeignEdit | ValueCause::ForeignDeletion)
            );
            let address = Address::unit(file.clone(), UnitPath::try_from(&conflict.unit)?);
            if changed && !held.contains(&conflict.unit) && self.settle.takes(&address, false) {
                record.entries.remove(&conflict.unit);
            }
        }
        Ok(record)
    }

    /// What the sync comes to, given what it found in the project's files.
    ///
    /// # Errors
    ///
    /// Fails for a file that cannot be read as its format.
    pub fn decide(self, found: Found) -> Result<Decided<'a>, SyncError> {
        let Found {
            plan,
            texts,
            taken,
            held,
            absent,
        } = found;
        let changes = self.changes(&plan, &texts, &held)?;
        let unchanged = self.unchanged(&plan)?;
        let untouched = Untouched { unchanged, taken };
        if changes.iter().any(Change::left) {
            let kept = match self.settle {
                Settle::Keep(kept) => !kept.is_empty(),
                Settle::Leave | Settle::Adopt | Settle::Replace | Settle::Merge => false,
            };
            return Ok(Decided::Conflicted {
                changes,
                recorded: kept.then(|| self.kept(&untouched, texts)).transpose()?,
            });
        }
        let values = plan.targets().map(TargetPlan::file);
        let records = Records {
            sync: self,
            untouched,
            absent,
            values: values
                .map(|file| ProjectFile::within(self.root, file))
                .collect::<Result<_, _>>()?,
            texts: texts.iter().map(|planned| planned.file.clone()).collect(),
        };
        let writes = Box::new(Writes {
            plan,
            texts,
            records,
        });
        Ok(Decided::Ready { changes, writes })
    }

    /// The units a plan leaves as the file holds them.
    fn unchanged(&self, plan: &Plan) -> Result<BTreeSet<(ProjectFile, UnitKey)>, SyncError> {
        let mut unchanged = BTreeSet::new();
        for target in plan.targets() {
            let file = ProjectFile::within(self.root, target.file())?;
            let outcomes = target.outcomes().iter();
            for (key, _) in outcomes.filter(|(_, outcome)| **outcome == Outcome::Unchanged) {
                unchanged.insert((file.clone(), key.try_into()?));
            }
        }
        Ok(unchanged)
    }

    /// Every unit and whole file the plans do not leave unchanged, and every unit a layout
    /// refuses, with what its file holds before the sync, file by file.
    fn changes(
        &self,
        plan: &Plan,
        texts: &[PlannedText],
        held: &BTreeMap<ProjectFile, Vec<u8>>,
    ) -> Result<Vec<Change<Offset>>, SyncError> {
        let reader = Reader::new(Some(self.declaration), self.state);
        let mut changes = Vec::new();
        for target in plan.targets() {
            let file = ProjectFile::within(self.root, target.file())?;
            let bytes = held.get(&file).map(Vec::as_slice);
            let (claimed, last) = (self.declaration.values(&file), self.state.values(&file));
            let mut refused = match claimed {
                Some(claimed) => refused(claimed, last, bytes)?,
                None => BTreeMap::new(),
            };
            let planned = unit_changes(target, &refused, last)?;
            for (unit, _) in &planned {
                refused.remove(unit);
            }
            let moved = planned
                .into_iter()
                .filter_map(|(unit, change)| Some((unit, change?)));
            let refused = refused
                .into_iter()
                .map(|(unit, reason)| (unit, UnitChange::refused(reason)));
            let Some(format) = target::format(claimed, last) else {
                continue;
            };
            let current = HeldValues::new(format.meros(), bytes);
            for (unit, change) in moved.chain(refused) {
                let value = current.at(&unit)?;
                let part = reader.unit(&file, &unit, Some(&change), value.as_ref());
                changes.push(Change {
                    file: file.clone(),
                    changed: Changed::Unit(change, part),
                });
            }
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

    /// What gens has written into a file once meros records `record`, none where no unit is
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

/// Each unit of a file's plan with what the sync does to it, if it does anything, where a layout
/// `refused` some and gens wrote what it did `last`.
pub(crate) fn unit_changes(
    planned: &TargetPlan,
    refused: &BTreeMap<UnitPath, &str>,
    last: Option<&WrittenValues>,
) -> Result<Vec<(UnitPath, Option<UnitChange>)>, SyncError> {
    let outcomes = planned.outcomes().iter();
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

/// Whether a unit holding `held` holds what its package declares.
fn agrees(declared: &Value, unit: &UnitPath, held: &HeldValue) -> bool {
    Value::try_from(held).is_ok_and(|held| match (unit, declared) {
        (UnitPath::Element { .. }, Value::List(items)) => items.contains(&held),
        (UnitPath::Element { .. }, _) => false,
        (UnitPath::Declared(_), declared) => held == *declared,
    })
}

/// The units a layout refuses to write now into a file holding `bytes`, and why: a crowded
/// refusal holds while the table holding the unit holds a value gens did not write.
///
/// # Errors
///
/// Fails for a file that cannot be read as its format.
pub fn refused<'a>(
    claimed: &'a ClaimedValues,
    last: Option<&WrittenValues>,
    bytes: Option<&[u8]>,
) -> Result<BTreeMap<UnitPath, &'a str>, SyncError> {
    let held = HeldValues::new(claimed.format.meros(), bytes);
    let mut refused = BTreeMap::new();
    for (unit, refusal) in &claimed.refused {
        let holds = match refusal.holds {
            Holds::Always => true,
            Holds::WhileCrowded => crowded(&held, unit, last)?,
        };
        if holds {
            refused.insert(unit.clone().into(), refusal.reason.as_str());
        }
    }
    Ok(refused)
}

/// Whether the table holding a unit holds a value besides it that gens did not write.
fn crowded(
    held: &HeldValues<'_>,
    unit: &Keys,
    last: Option<&WrittenValues>,
) -> Result<bool, SyncError> {
    let Some(parent) = unit.parent() else {
        return Ok(false);
    };
    let Some(table) = held.at(&parent.clone().into())? else {
        return Ok(false);
    };
    for key in last.into_iter().flat_map(|last| last.unaddressed.keys()) {
        UnitPath::try_from(key)?;
    }
    let written = |leaf: &UnitPath| {
        last.is_some_and(|last| last.units.keys().any(|written| written.covers(leaf)))
    };
    let mut leaves = Vec::new();
    leaves_of(parent, &table, &mut leaves);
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
    /// What meros wrote of the values, and why it stopped.
    ///
    /// # Errors
    ///
    /// Fails for a plan meros refused, with nothing written.
    pub fn values(
        &self,
        applied: Result<meros::Applied, ApplyError>,
    ) -> Result<Carried, SyncError> {
        let within = |file: &PathBuf| ProjectFile::within(self.sync.root, file);
        let (settled, stopped) = match applied {
            Ok(applied) => (applied.targets, None),
            Err(ApplyError::Io {
                file,
                source,
                settled,
            }) => (settled, Some(Stop::at(within(&file)?, &source))),
            Err(ApplyError::Changed { file, settled }) => {
                (settled, Some(Stop::changed(within(&file)?)))
            }
            Err(
                refused @ (ApplyError::InMemory { .. }
                | ApplyError::Conflicted { .. }
                | ApplyError::Unverified { .. }),
            ) => return Err(SyncError::Refused(refused)),
        };
        let values = settled
            .into_iter()
            .map(|AppliedTarget { file, record, .. }| Ok((within(&file)?, record.try_into()?)))
            .collect::<Result<_, SyncError>>()?;
        Ok(Carried {
            values,
            texts: Vec::new(),
            stopped,
        })
    }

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
                (UnitChange::Forced(cause), _, _) => {
                    write!(f, ": forced, {}{by}", value_cause(*cause))
                }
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

/// Why meros holds a value for no longer gens's.
pub(crate) fn value_cause(cause: ValueCause) -> &'static str {
    match cause {
        ValueCause::ForeignEdit => "edited since written",
        ValueCause::ForeignDeletion => "deleted since written",
        ValueCause::InnerComment => "holds a comment",
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use crate::fixture::{declaration, file, origin, refusing, values};
    use crate::hash::TextHash;
    use crate::held::HeldFile;
    use crate::origin::Source;
    use crate::state::{Kept, WrittenText};
    use crate::text::TextStep;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    const ROOT: &str = "/project";

    /// What a sync comes to in a project holding the `held` files, by their paths and texts.
    fn decide<'a, const N: usize>(
        declared: &'a Declaration,
        state: &'a State,
        settle: &'a Settle,
        held: [(&str, &str); N],
    ) -> Result<Decided<'a>, Box<dyn Error>> {
        let held: BTreeMap<ProjectFile, Vec<u8>> = held
            .map(|(path, text)| (file(path), text.as_bytes().to_vec()))
            .into();
        let sync = Sync::new(Path::new(ROOT), declared, state, settle)?;
        let mut taken = Vec::new();
        let mut targets = Vec::new();
        let (planned, refused) = sync.targets();
        refused.map_or(Ok(()), Err)?;
        for target in planned {
            let bytes = held.get(&ProjectFile::within(Path::new(ROOT), &target.file)?);
            let (target, from) = sync.take(target, bytes.map(Vec::as_slice))?;
            targets.push((target, bytes.cloned()));
            taken.push(from);
        }
        let texts = sync.texts().filter_map(|whole| {
            let bytes = held.get(whole.file()).cloned();
            let executable = false;
            match whole.decide(bytes.map(|bytes| HeldFile { bytes, executable }), settle) {
                TextStep::Decided(planned) => Some(planned),
                TextStep::Lost(_) => None,
            }
        });
        Ok(sync.decide(Found {
            texts: texts.collect(),
            plan: meros::plan(&meros::read_bytes(targets)?, &Force::Off)?,
            taken,
            absent: BTreeSet::new(),
            held,
        })?)
    }

    /// How a sync ends that writes the values of the `carried` files alone, and every file
    /// written whole that is one of them, or needs no write.
    fn ended<const N: usize>(
        decided: Decided<'_>,
        carried: [&str; N],
        stopped: Option<Stop>,
    ) -> Result<Ended, Box<dyn Error>> {
        let Decided::Ready { writes, .. } = decided else {
            return Err("conflicts".into());
        };
        let Writes {
            plan,
            texts,
            records,
        } = *writes;
        let carried = carried.map(file);
        let mut values = BTreeMap::new();
        for target in plan.targets() {
            let file = ProjectFile::within(Path::new(ROOT), target.file())?;
            if carried.contains(&file) {
                values.insert(file, target.record().clone().try_into()?);
            }
        }
        let texts = texts.into_iter();
        Ok(records.ended(Carried {
            values,
            texts: texts
                .filter(|planned| {
                    planned.decision.write().is_none() || carried.contains(&planned.file)
                })
                .collect(),
            stopped,
        })?)
    }

    fn recorded(state: &State, path: &str) -> Vec<(String, Acquired)> {
        let units = state.values(&file(path)).map(|written| &written.units);
        let units = units.into_iter().flatten();
        units
            .map(|(unit, written)| (unit.to_string(), written.acquired()))
            .collect()
    }

    fn stop(path: &str) -> Stop {
        Stop::at(file(path), &"read-only file system")
    }

    #[test]
    fn a_stopped_sync_records_what_it_wrote_and_keeps_the_rest_as_it_was() -> TestResult {
        let files = |value| {
            declaration([
                ("a.toml", values([("lints", value)])),
                ("b.toml", values([("lints", value)])),
            ])
        };
        let (first, second) = (files("warn"), files("deny"));
        let (none, leave) = (State::default(), Settle::Leave);
        let everything = ["a.toml", "b.toml"];
        let Ended::Done(before) = ended(decide(&first, &none, &leave, [])?, everything, None)?
        else {
            return Err("stopped".into());
        };

        let held = [
            ("a.toml", "lints = \"warn\"\n"),
            ("b.toml", "lints = \"warn\"\n"),
        ];
        let decided = || decide(&second, &before, &leave, held);
        let Ended::Stopped {
            recorded: Some(state),
            ..
        } = ended(decided()?, ["a.toml"], Some(stop("b.toml")))?
        else {
            return Err("records nothing".into());
        };
        assert_eq!(state.get(&file("b.toml")), before.get(&file("b.toml")));
        assert_ne!(state.get(&file("a.toml")), before.get(&file("a.toml")));

        assert_eq!(
            ended(decided()?, [], Some(stop("a.toml")))?,
            Ended::Stopped {
                stop: stop("a.toml"),
                recorded: None
            }
        );
        Ok(())
    }

    #[test]
    fn a_file_given_values_after_a_whole_text_keeps_the_record_of_the_text_until_they_are_written()
    -> TestResult {
        let text = "[lints]\n";
        let written = WrittenText {
            kept: Kept::Written(TextHash::of(text.as_bytes())),
            origin: origin(),
            registry: None,
            source: Source::Registry,
        };
        let before = State::from_iter([(file("a.toml"), Written::Whole(written))]);
        let declared = declaration([("a.toml", values([("lints.rust", "warn")]))]);
        let decided = || decide(&declared, &before, &Settle::Leave, [("a.toml", text)]);

        let Ended::Done(state) = ended(decided()?, ["a.toml"], None)? else {
            return Err("stopped".into());
        };
        assert_eq!(
            recorded(&state, "a.toml"),
            [("lints.rust".to_owned(), Acquired::Wrote)]
        );
        assert_eq!(
            ended(decided()?, [], Some(stop("a.toml")))?,
            Ended::Stopped {
                stop: stop("a.toml"),
                recorded: None
            }
        );
        Ok(())
    }

    #[test]
    fn what_keep_set_is_recorded_though_another_value_conflicts() -> TestResult {
        let declared = declaration([(
            "a.toml",
            values([("edition", "2024"), ("license", "MIT"), ("name", "gens")]),
        )]);
        let held = [(
            "a.toml",
            "edition = \"2024\"\nlicense = \"MIT\"\nname = \"mine\"\n",
        )];
        let state = State::default();
        for (kept, records) in [
            (BTreeSet::new(), None),
            (
                BTreeSet::from(["a.toml#edition".parse()?]),
                Some(vec![
                    ("edition".to_owned(), Acquired::Adopted),
                    ("license".to_owned(), Acquired::Adopted),
                ]),
            ),
        ] {
            let settle = Settle::Keep(kept);
            let Decided::Conflicted {
                changes,
                recorded: state,
            } = decide(&declared, &state, &settle, held)?
            else {
                return Err("no conflict".into());
            };
            let left: Vec<String> = changes
                .iter()
                .filter(|change| change.left())
                .map(|change| change.address().to_string())
                .collect();
            assert_eq!(left, ["a.toml#name"]);
            assert_eq!(state.map(|state| recorded(&state, "a.toml")), records);
        }
        Ok(())
    }

    #[test]
    fn a_crowded_table_refuses_a_value_until_gens_wrote_all_it_holds() -> TestResult {
        let units = [("lints.workspace", "true"), ("lints.rust", "warn")];
        let declared = declaration([("a.toml", refusing(units, ["lints.workspace"]))]);
        let claimed = declared.values(&file("a.toml")).ok_or("no values")?;
        let refuses = |last, text: Option<&str>| -> Result<bool, SyncError> {
            Ok(!refused(claimed, last, text.map(str::as_bytes))?.is_empty())
        };
        assert!(!refuses(None, None)?);
        assert!(!refuses(None, Some("lints.workspace = \"false\"\n"))?);
        assert!(!refuses(None, Some("[package]\nname = \"a\"\n"))?);
        assert!(refuses(None, Some("lints = \"warn\"\n"))?);
        assert!(refuses(None, Some("lints.rust = \"warn\"\n"))?);

        let leave = Settle::Leave;
        let state = State::default();
        let Ended::Done(state) = ended(decide(&declared, &state, &leave, [])?, ["a.toml"], None)?
        else {
            return Err("stopped".into());
        };
        let last = state.values(&file("a.toml"));
        assert!(!refuses(last, Some("lints.rust = \"warn\"\n"))?);
        assert!(refuses(
            last,
            Some("lints = { rust = \"warn\", clippy = 1 }\n")
        )?);
        Ok(())
    }
}
