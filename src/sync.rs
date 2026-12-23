//! The sync workflow: declaration and last state in, the changes to the project and the
//! state they leave out.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use gens_outputs::{
    Acquired, Address, Claim, ClaimedValues, DataFormat, Declaration, Holds, Keys, Lineage,
    ProjectFile, State, TextHash, UnitPath, Written, WrittenUnit, WrittenValues,
};
use gens_registries::{Dir, Pins, RegistryName};
use meros::{
    AppliedTarget, ApplyError, Cause, Force, Outcome, Plan, Policy, Record, Target, UnitKey, Value,
    ValueCause,
};

use crate::Result;
use crate::nickel::Nickel;
use crate::outputs::{
    HeldFile, PlannedText, TextChange, TextConflict, TextDecision, TextStep, WholeFile, Wrote,
};
use crate::registry::{self, Drafts};
use crate::state;
use crate::target;
use crate::trace::{Held, Part, Reader, Texts};

/// What a sync does with its plan: write it, or only report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Apply,
    Check,
}

/// How a sync settles the values the files hold that gens did not write, or lack though it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Settle {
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

/// A unit, or a file written whole, that the sync changes or cannot change, with its values and
/// where they come from.
#[derive(Debug)]
pub(crate) struct Change {
    address: Address,
    changed: Changed,
    part: Part,
}

impl Change {
    /// A unit, or a file written whole, holding a value gens did not write, set before gens or
    /// edited since, that `gens.ncl` can keep, with where the package defines it.
    pub(crate) fn keepable(&self) -> Option<(&Address, &Lineage)> {
        match self.changed {
            Changed::Unit(UnitChange::Conflict(UnitConflict::Edited | UnitConflict::Foreign))
            | Changed::Whole(TextChange::Conflict(TextConflict::Edited | TextConflict::Foreign)) => {
                Some((&self.address, self.part.keepable()?))
            }
            _ => None,
        }
    }

    /// Whether the sync left the unit or file as it is.
    pub(crate) fn left(&self) -> bool {
        matches!(
            self.changed,
            Changed::Unit(UnitChange::Conflict(_)) | Changed::Whole(TextChange::Conflict(_))
        )
    }
}

/// What a sync does to a unit or a file written whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Changed {
    Unit(UnitChange),
    Whole(TextChange),
}

/// What a sync does to a unit, when it does anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnitChange {
    Created,
    Replaced,
    Removed,
    Released,
    Forced(ValueCause),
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
    pub(crate) fn of(outcome: &Outcome, recorded: bool) -> Option<Self> {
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

    pub(crate) fn refused(reason: &str) -> Self {
        Self::Conflict(UnitConflict::Refused(reason.to_owned()))
    }
}

/// Where a sync leaves the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The files hold what the packages declare.
    Aligned,
    /// A check found changes to make.
    Pending,
    /// An owned value was edited, or a declared unit has no place; nothing was written.
    Conflicted,
    /// The files are written, some with overlapping changes left to resolve.
    Marked,
}

/// What a sync did.
#[derive(Debug)]
pub(crate) struct Synced {
    pub(crate) changes: Vec<Change>,
    pub(crate) verdict: Verdict,
}

/// Why a sync stopped before it wrote every file: the one it could not write, and the reason.
#[derive(Debug)]
pub(crate) struct Stop {
    file: ProjectFile,
    why: String,
}

impl Stop {
    const CHANGED: &str = "changed while gens was syncing";

    pub(crate) fn at(file: ProjectFile, why: &impl ToString) -> Self {
        let why = why.to_string();
        Self { file, why }
    }

    pub(crate) fn changed(file: ProjectFile) -> Self {
        Self::at(file, &Self::CHANGED)
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.why)
    }
}

impl Error for Stop {}

/// A sync that stopped after the state recorded other files as gens's: `gens.ncl` has to go on
/// declaring them.
#[derive(Debug)]
pub(crate) struct Recorded(Stop);

impl fmt::Display for Recorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for Recorded {}

pub(crate) fn sync(
    root: &Path,
    registries: &BTreeMap<RegistryName, Dir>,
    action: Action,
    settle: &Settle,
) -> Result<Synced> {
    let pins = match action {
        Action::Check => Pins::Locked,
        Action::Apply => Pins::Keep,
    };
    let declaration = registry::declaration(root, registries, pins, &Drafts::new())?;
    let state = state::load(root)?;
    switched(&declaration, &state)?;
    let mut targets = target::targets(root, &declaration, &state)?;
    let taken = match settle {
        Settle::Leave => BTreeSet::new(),
        _ => take(root, &mut targets, &declaration, settle)?,
    };
    let absent = targets
        .iter()
        .filter(|target| fs::symlink_metadata(&target.file).is_err())
        .map(|target| ProjectFile::within(root, &target.file))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let records: Vec<(PathBuf, Record)> = targets
        .iter()
        .map(|target| (target.file.clone(), target.record.clone()))
        .collect();
    let plan = meros::plan(&meros::read(targets)?, &Force::Off)?;
    let unchanged: BTreeSet<(PathBuf, UnitKey)> = plan
        .targets()
        .flat_map(|target| {
            target
                .outcomes()
                .iter()
                .filter(|(_, outcome)| **outcome == Outcome::Unchanged)
                .map(|(key, _)| (target.file().to_owned(), key.clone()))
        })
        .collect();
    let texts = plan_texts(root, &declaration, &state, settle)?;
    let mut reader = Reader {
        declaration: Some(&declaration),
        state: &state,
        texts: Texts::new(&Drafts::new()),
    };
    let refused = refused(root, &declaration, &state)?;
    let mut changes = changes(root, &plan, &refused, &state, &mut reader)?;
    changes.extend(texts.iter().filter_map(|planned| {
        Some(Change {
            changed: Changed::Whole(planned.decision.change()?),
            address: Address::whole(planned.file.clone()),
            part: reader.text_part(planned),
        })
    }));
    changes.sort_by(|change, other| change.address.file.cmp(&other.address.file));
    let verdict = verdict(&changes, action);
    let untouched = Untouched { unchanged, taken };
    if action == Action::Apply && matches!(verdict, Verdict::Aligned | Verdict::Marked) {
        write(root, plan, texts, &declaration, &state, &absent, &untouched)?;
    } else if verdict == Verdict::Conflicted
        && let Settle::Keep(kept) = settle
        && !kept.is_empty()
    {
        keep(root, records, texts, &declaration, &state, &untouched)?;
    }
    Ok(Synced { changes, verdict })
}

/// The bytes a project's file holds, none when it is absent.
pub(crate) fn held(root: &Path, file: &ProjectFile) -> Result<Option<Vec<u8>>> {
    gens_files::read(&file.under(root)).map_err(|error| format!("{file}: {error}").into())
}

/// Plans every file declared whole or last written whole.
fn plan_texts(
    root: &Path,
    declaration: &Declaration,
    state: &State,
    settle: &Settle,
) -> Result<Vec<PlannedText>> {
    WholeFile::all(declaration, state)
        .map(|whole| {
            let held = held_file(root, whole.file())?;
            Ok(match whole.decide(held, settle) {
                TextStep::Decided(planned) => planned,
                TextStep::Lost(lost) => {
                    let mut versions = gens_git::versions(root, lost.file().as_path());
                    let text = versions.find(|version| lost.is(version));
                    lost.found(text)
                }
            })
        })
        .collect()
}

/// What the project holds of a file.
pub(crate) fn held_file(root: &Path, file: &ProjectFile) -> Result<Option<HeldFile>> {
    held(root, file)?
        .map(|bytes| {
            let executable = gens_files::executes(&file.under(root))
                .map_err(|error| format!("{file}: {error}"))?;
            Ok(HeldFile { bytes, executable })
        })
        .transpose()
}

/// Writes the planned files, each only if it still holds what was read, up to the first that
/// fails, or none when the sync `stopped` before. Returns the files that hold what was planned,
/// those that needed no write among them, and why the sync stopped.
fn write_texts(
    root: &Path,
    planned: Vec<PlannedText>,
    mut stopped: Option<Stop>,
) -> (Vec<PlannedText>, Option<Stop>) {
    let mut settled = Vec::with_capacity(planned.len());
    for planned in planned {
        if planned.decision.leaves() {
            settled.push(planned);
            continue;
        }
        if stopped.is_some() {
            continue;
        }
        if let Err(stop) = write_text(root, &planned) {
            stopped = Some(stop);
            continue;
        }
        if planned.decision.executes()
            && let Err(why) = gens_files::execute(&planned.file.under(root))
        {
            stopped = Some(Stop::at(planned.file.clone(), &why));
        }
        settled.push(planned);
    }
    (settled, stopped)
}

/// Writes one planned file's text, or removes the file.
fn write_text(root: &Path, planned: &PlannedText) -> std::result::Result<(), Stop> {
    let file = || planned.file.clone();
    let path = planned.file.under(root);
    let now = gens_files::read(&path).map_err(|why| Stop::at(file(), &why))?;
    if now.as_deref().map(TextHash::of) != planned.read {
        return Err(Stop::changed(file()));
    }
    let written = match &planned.decision {
        TextDecision::Write { text, .. } => gens_files::replace(&path, text),
        TextDecision::Remove => gens_files::remove(root, &path),
        TextDecision::Leave(_)
        | TextDecision::Execute(_)
        | TextDecision::Release
        | TextDecision::Conflict(_) => Ok(()),
    };
    written.map_err(|why| Stop::at(file(), &why))
}

/// Writes what a sync planned and records it. A write that fails stops the sync: the files written
/// by then are recorded, and each other file keeps its last record.
fn write(
    root: &Path,
    plan: Plan,
    texts: Vec<PlannedText>,
    declaration: &Declaration,
    before: &State,
    absent: &BTreeSet<ProjectFile>,
    untouched: &Untouched,
) -> Result<()> {
    let mut unsettled = plan
        .targets()
        .map(|target| ProjectFile::within(root, target.file()))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let whole: Vec<ProjectFile> = texts.iter().map(|planned| planned.file.clone()).collect();
    let (values, stopped) = apply(root, plan)?;
    let (texts, mut stopped) = write_texts(root, texts, stopped);

    let mut records = BTreeMap::new();
    for target in values {
        let file = ProjectFile::within(root, &target.file)?;
        let created =
            absent.contains(&file) || before.values(&file).is_some_and(|last| last.created);
        if created
            && target.record.entries.is_empty()
            && let Err(why) = remove_empty(root, &target.file)
        {
            stopped.get_or_insert_with(|| Stop::at(file, &why));
            continue;
        }
        unsettled.remove(&file);
        records.insert(file, (target.record, created));
    }
    let settled: BTreeSet<&ProjectFile> = texts.iter().map(|planned| &planned.file).collect();
    unsettled.extend(whole.into_iter().filter(|file| !settled.contains(file)));

    let mut state: State = written(root, records, declaration, before, untouched)?
        .into_iter()
        .map(|(file, values)| (file, Written::Values(values)))
        .collect();
    for planned in texts {
        if let Some(text) = planned.decision.written() {
            state.insert(planned.file, Written::Whole(text));
        }
    }
    for file in &unsettled {
        state.revert(file, before);
    }
    match stopped {
        Some(stop) if state == *before => Err(stop.into()),
        Some(stop) => {
            state::save(root, &state)?;
            Err(Recorded(stop).into())
        }
        None => state::save(root, &state),
    }
}

/// Records what `--keep` set in `gens.ncl`, though other values conflict and the sync writes
/// nothing: each value and whole file it takes whose file holds already what gens would write.
fn keep(
    root: &Path,
    records: Vec<(PathBuf, Record)>,
    texts: Vec<PlannedText>,
    declaration: &Declaration,
    before: &State,
    untouched: &Untouched,
) -> Result<()> {
    let records = records
        .into_iter()
        .map(|(path, mut record)| {
            let file = ProjectFile::within(root, &path)?;
            record.entries.retain(|key, _| untouched.takes(&path, key));
            record.comments.retain(|key, _| untouched.takes(&path, key));
            record.containers.clear();
            Ok((file, (record, false)))
        })
        .collect::<Result<_>>()?;
    let mut state = before.clone();
    for (file, kept) in written(root, records, declaration, before, untouched)? {
        state.absorb(file, kept);
    }
    for planned in texts {
        let recorded = before.whole(&planned.file);
        if let Some(text) = planned.decision.written()
            && planned.read == Some(text.kept.hash())
            && recorded.is_none_or(|recorded| recorded.kept.hash() != text.kept.hash())
        {
            state.insert(planned.file, Written::Whole(text));
        }
    }
    state::save(root, &state)
}

/// Writes the values a sync planned. Returns the files that hold what was planned, those that
/// needed no write among them, and why the sync stopped.
fn apply(root: &Path, plan: Plan) -> Result<(Vec<AppliedTarget>, Option<Stop>)> {
    match meros::apply(plan) {
        Ok(applied) => Ok((applied.targets, None)),
        Err(ApplyError::Io {
            file,
            source,
            settled,
        }) => {
            let stop = Stop::at(ProjectFile::within(root, &file)?, &source);
            Ok((settled, Some(stop)))
        }
        Err(ApplyError::Changed { file, settled }) => {
            let stop = Stop::changed(ProjectFile::within(root, &file)?);
            Ok((settled, Some(stop)))
        }
        Err(
            error @ (ApplyError::InMemory { .. }
            | ApplyError::Conflicted { .. }
            | ApplyError::Unverified { .. }),
        ) => Err(error.into()),
    }
}

/// Fails for a file an output now writes whole that gens wrote values into: the release of the
/// values and the text would write one file in one sync.
fn switched(declaration: &Declaration, state: &State) -> Result<()> {
    for (file, written) in state {
        if let Written::Values(values) = written
            && declaration.whole(file).is_some()
            && !values.record.entries.is_empty()
        {
            return Err(format!(
                "{file}: switches from values to a whole file; sync once without it first"
            )
            .into());
        }
    }
    Ok(())
}

/// Records as gens's what `settle` takes of the values the project's files hold at declared
/// units, and forgets the recorded values it takes that the project edited or deleted and that are
/// no unit in the file now, until neither changes the plan: it then writes the package's values.
/// Returns the units recorded.
fn take(
    root: &Path,
    targets: &mut [Target],
    declaration: &Declaration,
    settle: &Settle,
) -> Result<BTreeSet<(PathBuf, UnitKey)>> {
    let mut taken = BTreeSet::new();
    for target in targets {
        let file = ProjectFile::within(root, &target.file)?;
        let Some(claimed) = declaration.values(&file) else {
            continue;
        };
        loop {
            let record = settled(target, &file, claimed, settle)?;
            if record == target.record {
                break;
            }
            let anew = record
                .entries
                .iter()
                .filter(|(key, entry)| target.record.entries.get(*key) != Some(*entry))
                .map(|(key, _)| (target.file.clone(), key.clone()));
            taken.extend(anew);
            target.record = record;
        }
    }
    Ok(taken)
}

/// The record of a target with each unit `settle` takes of those its plan finds in conflict, or
/// unchanged and not gens's. Any other unit is gens's already or the project's, as an element it
/// added to a list.
fn settled(
    target: &Target,
    file: &ProjectFile,
    claimed: &ClaimedValues,
    settle: &Settle,
) -> Result<Record> {
    let snapshot = meros::read(vec![target.clone()])?;
    let plan = meros::plan(&snapshot, &Force::Off)?;
    let open = |key: &UnitKey| {
        plan.targets()
            .any(|planned| match planned.outcomes().get(key) {
                Some(Outcome::Conflict(_)) => true,
                Some(Outcome::Unchanged) => !planned.record().entries.contains_key(key),
                _ => false,
            })
    };
    let mut held = BTreeSet::new();
    let mut record = meros::adopt(&snapshot, &target.file, |key, value| {
        held.insert(key.clone());
        let unit = UnitPath::try_from(key).ok()?;
        let agrees = agrees(&claimed.claim(&unit)?.declared.value, &unit, value);
        let address = Address::unit(file.clone(), unit);
        (open(key) && settle.takes(&address, agrees)).then_some(Policy::Enforce)
    })?;
    for conflict in plan.conflicts() {
        let changed = matches!(
            conflict.cause,
            Cause::Value(ValueCause::ForeignEdit | ValueCause::ForeignDeletion)
        );
        let address = Address::unit(file.clone(), UnitPath::try_from(&conflict.unit)?);
        if changed && !held.contains(&conflict.unit) && settle.takes(&address, false) {
            record.entries.remove(&conflict.unit);
        }
    }
    Ok(record)
}

/// Whether a unit holding `held` holds what its package declares.
fn agrees(declared: &Value, unit: &UnitPath, held: &Value) -> bool {
    match (unit, declared) {
        (UnitPath::Element { .. }, Value::List(items)) => items.contains(held),
        (UnitPath::Element { .. }, _) => false,
        (UnitPath::Declared(_), declared) => held == declared,
    }
}

/// The units a layout refuses to write now, and why: a crowded refusal holds while the table
/// holding the unit holds a value gens did not write.
pub(crate) fn refused<'a>(
    root: &Path,
    declaration: &'a Declaration,
    state: &State,
) -> Result<Vec<(&'a ProjectFile, &'a Keys, &'a str)>> {
    let mut nickel = Nickel::new([]);
    let mut refused = Vec::new();
    for (file, unit, refusal) in declaration.refused() {
        let holds = match refusal.holds {
            Holds::Always => true,
            Holds::WhileCrowded => crowded(&mut nickel, root, file, unit, state)?,
        };
        if holds {
            refused.push((file, unit, refusal.reason.as_str()));
        }
    }
    Ok(refused)
}

/// Whether the table holding a unit holds a value besides it that gens did not write.
fn crowded(
    nickel: &mut Nickel,
    root: &Path,
    file: &ProjectFile,
    unit: &Keys,
    state: &State,
) -> Result<bool> {
    let path = file.under(root);
    let Some(parent) = unit.parent().filter(|_| path.is_file()) else {
        return Ok(false);
    };
    let Some(table) = nickel.data_at(&path, parent.as_slice())? else {
        return Ok(false);
    };
    let recorded: Vec<UnitPath> = state
        .values(file)
        .into_iter()
        .flat_map(|written| written.record.entries.keys().map(UnitPath::try_from))
        .collect::<std::result::Result<_, _>>()?;
    let mut leaves = Vec::new();
    leaves_of(parent, &table, &mut leaves);
    Ok(leaves
        .iter()
        .filter(|leaf| *leaf != unit)
        .map(|leaf| UnitPath::from(leaf.clone()))
        .any(|leaf| !recorded.iter().any(|written| written.covers(&leaf))))
}

/// The paths of a value's leaves: what is not a table.
fn leaves_of(path: Keys, value: &serde_json::Value, into: &mut Vec<Keys>) {
    match value.as_object() {
        Some(table) => {
            for (key, value) in table {
                leaves_of(path.child(key), value, into);
            }
        }
        None => into.push(path),
    }
}

/// Every unit the plan does not leave unchanged, and every unit a layout refuses, with what its
/// file holds before the sync.
fn changes(
    root: &Path,
    plan: &Plan,
    refused: &[(&ProjectFile, &Keys, &str)],
    state: &State,
    reader: &mut Reader<'_>,
) -> Result<Vec<Change>> {
    let mut reported = Vec::new();
    for target in plan.targets() {
        let file = ProjectFile::within(root, target.file())?;
        let entries = state.values(&file).map(|written| &written.record.entries);
        let refusals: BTreeMap<UnitPath, &str> = refused
            .iter()
            .filter(|(refused, _, _)| **refused == file)
            .map(|(_, unit, reason)| ((*unit).clone().into(), *reason))
            .collect();
        let mut changed = Vec::new();
        for (key, outcome) in target.outcomes() {
            let unit = UnitPath::try_from(key)?;
            let recorded = entries.is_some_and(|entries| entries.contains_key(key));
            let change = match refusals.get(&unit) {
                Some(reason) => Some(UnitChange::refused(reason)),
                None => UnitChange::of(outcome, recorded),
            };
            changed.extend(change.map(|change| (unit, change)));
        }
        if changed.is_empty() {
            continue;
        }
        let current = Held::new(DataFormat::of(&file)?.meros(), held(root, &file)?);
        for (unit, change) in changed {
            reported.push(Change {
                part: reader.part(&file, &unit, Some(&change), current.at(&unit)?.as_ref()),
                address: Address::unit(file.clone(), unit),
                changed: Changed::Unit(change),
            });
        }
    }
    for (file, unit, reason) in refused {
        let unit = UnitPath::from((*unit).clone());
        let address = Address::unit((*file).clone(), unit.clone());
        if !reported.iter().any(|change| change.address == address) {
            let change = UnitChange::refused(reason);
            reported.push(Change {
                part: reader.part(file, &unit, Some(&change), None),
                address,
                changed: Changed::Unit(change),
            });
        }
    }
    Ok(reported)
}

fn verdict(changes: &[Change], action: Action) -> Verdict {
    if changes.iter().any(Change::left) {
        Verdict::Conflicted
    } else if action == Action::Check && !changes.is_empty() {
        Verdict::Pending
    } else if changes
        .iter()
        .any(|change| change.changed == Changed::Whole(TextChange::Wrote(Wrote::Marked)))
    {
        Verdict::Marked
    } else {
        Verdict::Aligned
    }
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

/// The units a sync leaves as the file holds them, and those it records for the project's flags.
struct Untouched {
    unchanged: BTreeSet<(PathBuf, UnitKey)>,
    taken: BTreeSet<(PathBuf, UnitKey)>,
}

impl Untouched {
    /// Whether the sync takes a unit for the project's flags and leaves it as the file holds it.
    fn takes(&self, file: &Path, key: &UnitKey) -> bool {
        let at = (file.to_owned(), key.clone());
        self.unchanged.contains(&at) && self.taken.contains(&at)
    }

    /// Whether gens holds a unit as the file held it: taken now, or lying in or around one
    /// `adopted` before.
    fn adopts(&self, file: &Path, key: &UnitKey, unit: &UnitPath, adopted: &[&UnitPath]) -> bool {
        let at = (file.to_owned(), key.clone());
        let before = |other: &&UnitPath| other.covers(unit) || unit.covers(other);
        self.unchanged.contains(&at) && (self.taken.contains(&at) || adopted.iter().any(before))
    }
}

/// The values an applied plan leaves recorded, per file still holding owned units; those adopted
/// as the file held them and left so since stay marked.
fn written(
    root: &Path,
    records: BTreeMap<ProjectFile, (Record, bool)>,
    declaration: &Declaration,
    before: &State,
    untouched: &Untouched,
) -> Result<BTreeMap<ProjectFile, WrittenValues>> {
    let mut files = BTreeMap::new();
    for (file, (record, created)) in records {
        if record.entries.is_empty() {
            continue;
        }
        let path = file.under(root);
        let declared = declaration.values(&file);
        let last = before.values(&file);
        let adopted: Vec<&UnitPath> = last
            .into_iter()
            .flat_map(|last| &last.units)
            .filter(|(_, written)| written.acquired == Acquired::Adopted)
            .map(|(unit, _)| unit)
            .collect();
        let mut units = BTreeMap::new();
        let mut registries = BTreeMap::new();
        for (key, entry) in &record.entries {
            let unit = UnitPath::try_from(key)?;
            let Some(lineage) = lineage(&unit, declared, last) else {
                continue;
            };
            let owned = matches!(entry, meros::Entry::Owned { .. });
            let written = WrittenUnit {
                source: lineage.source,
                acquired: if owned && untouched.adopts(&path, key, &unit, &adopted) {
                    Acquired::Adopted
                } else {
                    Acquired::Wrote
                },
                origin: lineage.origin,
            };
            if let Some(registry) = lineage.registry {
                registries.insert(written.origin.package().clone(), registry);
            }
            units.insert(unit, written);
        }
        let values = WrittenValues {
            format: DataFormat::of(&file)?,
            record,
            units,
            registries,
            containers: target::containers(declared, last),
            created,
        };
        files.insert(file, values);
    }
    Ok(files)
}

/// Removes a file holding nothing: no value, no comment. gens created it, and no longer writes
/// into it.
fn remove_empty(root: &Path, path: &Path) -> Result<()> {
    match gens_files::read(path)? {
        Some(bytes) if matches!(bytes.trim_ascii(), b"" | b"{}") => {
            Ok(gens_files::remove(root, path)?)
        }
        Some(_) | None => Ok(()),
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.address)?;
        let Part { held, next, .. } = &self.part;
        let (held, next) = (held.as_deref(), next.as_deref());
        let said = self.part.said_briefly();
        let by = said
            .as_deref()
            .map_or_else(String::new, |said| format!(", {said}"));
        let by = by.as_str();
        match &self.changed {
            Changed::Unit(change) => match (change, held, next) {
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
                (UnitChange::Conflict(conflict), _, _) => self.conflict(
                    f,
                    match conflict {
                        UnitConflict::Edited
                        | UnitConflict::Foreign
                        | UnitConflict::Deleted
                        | UnitConflict::Commented => by,
                        UnitConflict::Duplicate
                        | UnitConflict::Misplaced
                        | UnitConflict::Unhashable
                        | UnitConflict::Refused(_) => "",
                    },
                ),
            },
            Changed::Whole(change) => match change {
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
                TextChange::Conflict(conflict) => self.conflict(
                    f,
                    match conflict {
                        TextConflict::Edited
                        | TextConflict::Foreign
                        | TextConflict::Deleted
                        | TextConflict::Overlapping => by,
                        TextConflict::Unmergeable(_) => "",
                    },
                ),
            },
        }
    }
}

impl Change {
    fn conflict(&self, f: &mut fmt::Formatter<'_>, by: &str) -> fmt::Result {
        let (said, flags) = self.part.conflict_said();
        write!(f, ": conflict, {said}{by}")?;
        match flags {
            Some(flags) => write!(f, "; {flags}"),
            None => Ok(()),
        }
    }
}

pub(crate) fn value_cause(cause: ValueCause) -> &'static str {
    match cause {
        ValueCause::ForeignEdit => "edited since written",
        ValueCause::ForeignDeletion => "deleted since written",
        ValueCause::InnerComment => "holds a comment",
    }
}
