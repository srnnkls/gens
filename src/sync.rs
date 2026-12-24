//! The sync workflow: declaration and last state in, the changes to the project and the
//! state they leave out.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use gens_registries::{Dir, Pins, RegistryName};
use meros::{
    AppliedTarget, ApplyError, Cause, Force, Outcome, Plan, Policy, Record, Target, UnitKey, Value,
    ValueCause,
};

use crate::Result;
use crate::declaration::{ClaimedFile, Declaration};
use crate::nickel::Nickel;
use crate::registry::{self, Drafts};
use crate::state::{self, State, Written, WrittenText};
use crate::target;
use crate::text::{self, Planned};
use crate::trace::{Held, Part, Reader, Texts};
use crate::unit::{Keys, Lineage, ProjectFile, Source, UnitPath};

/// What a sync does with its plan: write it, or only report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Apply,
    Check,
}

/// What a sync does with a unit, or a file written whole, where the file holds a value gens did
/// not write, or lacks one gens wrote: leave it; adopt it where the file agrees with the
/// package, recording it as gens's; replace it, recording it and writing the package's value; or
/// adopt and also record the units `--keep` set in `gens.ncl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Existing {
    Leave,
    Adopt,
    Replace,
    /// Leaves values, and merges what the package changes into an edited file written whole.
    Merge,
    Kept(BTreeSet<(ProjectFile, Option<UnitPath>)>),
}

impl Existing {
    /// Whether the sync records a unit, or a file written whole, as gens's, given whether the
    /// file holds the value the package declares there.
    pub(crate) fn takes(&self, file: &ProjectFile, unit: Option<&UnitPath>, agrees: bool) -> bool {
        match self {
            Self::Leave | Self::Merge => false,
            Self::Adopt => agrees,
            Self::Replace => true,
            Self::Kept(kept) => agrees || kept.contains(&(file.clone(), unit.cloned())),
        }
    }
}

/// A unit, or a file written whole, that the sync changes or cannot change, with its values and
/// where they come from.
#[derive(Debug)]
pub(crate) struct Change {
    file: ProjectFile,
    unit: Option<UnitPath>,
    changed: Changed,
    part: Part,
}

impl Change {
    /// A unit, or a file written whole, holding a value gens did not write, set before gens or
    /// edited since, that `gens.ncl` can keep, with where the package defines it.
    pub(crate) fn keepable(&self) -> Option<(&ProjectFile, Option<&UnitPath>, &Lineage)> {
        match self.changed {
            Changed::Conflict(Cause::Value(ValueCause::ForeignEdit), _) => {
                Some((&self.file, self.unit.as_ref(), self.part.keepable()?))
            }
            _ => None,
        }
    }

    /// Whether the sync left the unit or file as it is.
    pub(crate) fn left(&self) -> bool {
        matches!(
            self.changed,
            Changed::Conflict(..) | Changed::Refused(_) | Changed::Overlaps
        )
    }
}

/// What a sync does to a unit or a file written whole, when it does anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Changed {
    Created,
    Replaced,
    Removed,
    Released,
    /// Given what the package changes beside the project's edits.
    Merged,
    /// Given both versions of the lines the package and the project change, between markers.
    Marked,
    /// Left as it is: the package and the project change the same lines.
    Overlaps,
    /// Given the execute bits its text is marked with.
    Executable,
    Forced(ValueCause),
    /// Left as it is, and why; whether gens had written it.
    Conflict(Cause, bool),
    /// Left as it is, for the reason a layout gives.
    Refused(String),
}

impl Changed {
    fn of(outcome: &Outcome, recorded: bool) -> Option<Self> {
        Some(match outcome {
            Outcome::Unchanged => return None,
            Outcome::Created => Self::Created,
            Outcome::Replaced => Self::Replaced,
            Outcome::Removed => Self::Removed,
            Outcome::Released => Self::Released,
            Outcome::Forced(cause) => Self::Forced(*cause),
            Outcome::Conflict(conflict) => Self::Conflict(conflict.cause, recorded),
        })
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
    existing: &Existing,
) -> Result<Synced> {
    let pins = match action {
        Action::Check => Pins::Locked,
        Action::Apply => Pins::Keep,
    };
    let declaration = registry::declaration(root, registries, pins, &Drafts::new())?;
    let state = state::load(root)?;
    switched(&declaration, &state)?;
    let mut targets = target::targets(root, &declaration, &state)?;
    let taken = match existing {
        Existing::Leave => BTreeSet::new(),
        _ => take(root, &mut targets, &declaration, existing)?,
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
    let texts = text::plan(root, &declaration, &state, existing)?;
    let mut reader = Reader {
        declaration: &declaration,
        state: &state,
        texts: Texts::new(&Drafts::new()),
        evaluated: true,
    };
    let refused = refused(root, &declaration, &state)?;
    let mut changes = changes(root, &plan, &refused, &mut reader)?;
    changes.extend(texts.iter().filter_map(|planned| {
        let kind = planned.changed.clone()?;
        Some(Change {
            file: planned.file.clone(),
            unit: None,
            part: reader.text_part(&planned.file, Some(planned)),
            changed: kind,
        })
    }));
    changes.sort_by(|change, other| change.file.cmp(&other.file));
    let verdict = verdict(&changes, action);
    let untouched = Untouched { unchanged, taken };
    if action == Action::Apply && matches!(verdict, Verdict::Aligned | Verdict::Marked) {
        write(root, plan, texts, &declaration, &state, &absent, &untouched)?;
    } else if verdict == Verdict::Conflicted && matches!(existing, Existing::Kept(_)) {
        keep(root, records, texts, &declaration, &state, &untouched)?;
    }
    Ok(Synced { changes, verdict })
}

/// The bytes a project's file holds, none when it is absent.
pub(crate) fn held(root: &Path, file: &ProjectFile) -> Result<Option<Vec<u8>>> {
    match fs::read(file.under(root)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{file}: {error}").into()),
    }
}

/// Writes what a sync planned and records it. A write that fails stops the sync: the files written
/// by then are recorded, and each other file keeps its last record.
fn write(
    root: &Path,
    plan: Plan,
    texts: Vec<Planned>,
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
    let (texts, mut stopped) = text::apply(root, texts, stopped);

    let mut records = BTreeMap::new();
    for target in values {
        let file = ProjectFile::within(root, &target.file)?;
        let created =
            absent.contains(&file) || before.get(&file).is_some_and(|written| written.created);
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

    let mut state = written(root, records, declaration, before, untouched)?;
    for planned in texts {
        if let Some(text) = planned.written {
            let written = written_whole(text, &planned.file, declaration);
            state.insert(planned.file, written);
        }
    }
    for file in &unsettled {
        state.revert(file, before);
    }
    match stopped {
        Some(stop) if state::same(&state, before)? => Err(stop.into()),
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
    texts: Vec<Planned>,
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
        let recorded = before
            .get(&planned.file)
            .and_then(|last| last.text.as_ref());
        if let Some(text) = planned.written
            && planned.read.as_deref() == Some(&*text.kept.hash())
            && recorded.is_none_or(|recorded| recorded.kept.hash() != text.kept.hash())
        {
            let written = written_whole(text, &planned.file, declaration);
            state.insert(planned.file, written);
        }
    }
    state::save(root, &state)
}

/// What the state holds of a file written whole.
fn written_whole(text: WrittenText, file: &ProjectFile, declaration: &Declaration) -> Written {
    let registries = declaration
        .text_lineage(file)
        .and_then(|lineage| Some((text.origin.package().to_owned(), lineage.registry?)))
        .into_iter()
        .collect();
    Written {
        text: Some(text),
        registries,
        ..Written::default()
    }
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
    for (file, _) in declaration.texts() {
        let Some(written) = state.get(file) else {
            continue;
        };
        if written.text.is_none() && !written.record.entries.is_empty() {
            return Err(format!(
                "{file}: switches from values to a whole file; sync once without it first"
            )
            .into());
        }
    }
    Ok(())
}

/// Records as gens's what `existing` takes of the values the project's files hold at declared
/// units, and forgets the recorded values it takes that the project edited or deleted and that are
/// no unit in the file now, until neither changes the plan: it then writes the package's values.
/// Returns the units recorded.
fn take(
    root: &Path,
    targets: &mut [Target],
    declaration: &Declaration,
    existing: &Existing,
) -> Result<BTreeSet<(PathBuf, UnitKey)>> {
    let mut taken = BTreeSet::new();
    for target in targets {
        let file = ProjectFile::within(root, &target.file)?;
        let Some(claimed) = declaration.file(&file) else {
            continue;
        };
        loop {
            let record = settled(target, &file, claimed, existing)?;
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

/// The record of a target with each unit `existing` takes of those its plan finds in conflict, or
/// unchanged and not gens's. Any other unit is gens's already or the project's, as an element it
/// added to a list.
fn settled(
    target: &Target,
    file: &ProjectFile,
    claimed: &ClaimedFile,
    existing: &Existing,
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
        (open(key) && existing.takes(file, Some(&unit), agrees)).then_some(Policy::Enforce)
    })?;
    for conflict in plan.conflicts() {
        let changed = matches!(
            conflict.cause,
            Cause::Value(ValueCause::ForeignEdit | ValueCause::ForeignDeletion)
        );
        let unit = UnitPath::try_from(&conflict.unit)?;
        if changed && !held.contains(&conflict.unit) && existing.takes(file, Some(&unit), false) {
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
        if !refusal.crowded || crowded(&mut nickel, root, file, unit, state)? {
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
        .get(file)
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
    reader: &mut Reader<'_>,
) -> Result<Vec<Change>> {
    let mut reported = Vec::new();
    for target in plan.targets() {
        let file = ProjectFile::within(root, target.file())?;
        let entries = reader
            .state
            .get(&file)
            .map(|written| &written.record.entries);
        let refusals: BTreeMap<UnitPath, &str> = refused
            .iter()
            .filter(|(refused, _, _)| **refused == file)
            .map(|(_, unit, reason)| ((*unit).clone().into(), *reason))
            .collect();
        let changed: Vec<(UnitPath, Changed, &Outcome)> = target
            .outcomes()
            .iter()
            .filter_map(|(key, outcome)| {
                let unit = match UnitPath::try_from(key) {
                    Ok(unit) => unit,
                    Err(error) => return Some(Err(error)),
                };
                let recorded = entries.is_some_and(|entries| entries.contains_key(key));
                let changed = match refusals.get(&unit) {
                    Some(reason) => Changed::Refused((*reason).to_owned()),
                    None => Changed::of(outcome, recorded)?,
                };
                Some(Ok((unit, changed, outcome)))
            })
            .collect::<std::result::Result<_, _>>()?;
        if changed.is_empty() {
            continue;
        }
        let current = Held::new(file.format()?, held(root, &file)?);
        for (unit, changed, outcome) in changed {
            let refusal = match &changed {
                Changed::Refused(reason) => Some(reason.as_str()),
                _ => None,
            };
            reported.push(Change {
                part: reader.part(&file, &unit, outcome, current.at(&unit)?.as_ref(), refusal),
                file: file.clone(),
                unit: Some(unit),
                changed,
            });
        }
    }
    for (file, unit, reason) in refused {
        let unit = UnitPath::from((*unit).clone());
        let reported_already = reported
            .iter()
            .any(|change| change.file == **file && change.unit.as_ref() == Some(&unit));
        if !reported_already {
            reported.push(Change {
                part: reader.part(file, &unit, &Outcome::Unchanged, None, Some(reason)),
                file: (*file).clone(),
                unit: Some(unit),
                changed: Changed::Refused((*reason).to_owned()),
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
        .any(|change| change.changed == Changed::Marked)
    {
        Verdict::Marked
    } else {
        Verdict::Aligned
    }
}

/// Where a unit comes from: the output declaring it now, else the one that wrote it.
fn lineage(
    file: &ProjectFile,
    unit: &UnitPath,
    declaration: &Declaration,
    state: &State,
) -> Option<Lineage> {
    declaration
        .lineage(file, unit)
        .or_else(|| state.lineage(file, unit))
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

/// The state an applied plan leaves: per file still holding owned units, its record, the
/// lineage of each unit, the containers they lie in, the units adopted as the file held them and
/// left so since, and whether gens created it.
fn written(
    root: &Path,
    records: BTreeMap<ProjectFile, (Record, bool)>,
    declaration: &Declaration,
    before: &State,
    untouched: &Untouched,
) -> Result<State> {
    let mut state = State::default();
    for (file, (record, created)) in records {
        if record.entries.is_empty() {
            continue;
        }
        let path = file.under(root);
        let containers = target::containers(declaration.file(&file), before.get(&file));
        let recorded: Vec<(UnitPath, &UnitKey, &meros::Entry)> = record
            .entries
            .iter()
            .map(|(key, entry)| Ok((UnitPath::try_from(key)?, key, entry)))
            .collect::<Result<_>>()?;
        let lineages: Vec<(UnitPath, Lineage)> = recorded
            .iter()
            .filter_map(|(unit, ..)| {
                let lineage = lineage(&file, unit, declaration, before)?;
                Some((unit.clone(), lineage))
            })
            .collect();
        let sources = lineages
            .iter()
            .filter(|(_, lineage)| lineage.source != Source::Registry)
            .map(|(unit, lineage)| (unit.clone(), lineage.source))
            .collect();
        let registries = lineages
            .iter()
            .filter_map(|(_, lineage)| {
                let registry = lineage.registry.clone()?;
                Some((lineage.origin.package().to_owned(), registry))
            })
            .collect();
        let before: Vec<&UnitPath> = before
            .get(&file)
            .into_iter()
            .flat_map(|last| &last.adopted)
            .collect();
        let adopted = recorded
            .iter()
            .filter(|(unit, key, entry)| {
                matches!(entry, meros::Entry::Owned { .. })
                    && untouched.adopts(&path, key, unit, &before)
            })
            .map(|(unit, ..)| unit.clone())
            .collect();
        let written = Written {
            record,
            adopted,
            registries,
            origins: lineages
                .into_iter()
                .map(|(unit, lineage)| (unit, lineage.origin))
                .collect(),
            sources,
            containers,
            text: None,
            created,
        };
        state.insert(file, written);
    }
    Ok(state)
}

/// Removes a file holding nothing: no value, no comment. gens created it, and no longer writes
/// into it.
fn remove_empty(root: &Path, path: &Path) -> Result<()> {
    match fs::read_to_string(path) {
        Ok(text) if matches!(text.trim(), "" | "{}") => text::remove(root, path),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(unit) = &self.unit {
            write!(f, "#{unit}")?;
        }
        let Part { held, next, .. } = &self.part;
        let (held, next) = (held.as_deref(), next.as_deref());
        let said = self.part.said_briefly();
        let by = said
            .as_deref()
            .map_or_else(String::new, |said| format!(", {said}"));
        match (&self.changed, held, next) {
            (Changed::Created, _, Some(next)) => write!(f, ": created {next}{by}"),
            (Changed::Created, _, None) => write!(f, ": created{by}"),
            (Changed::Replaced, Some(held), Some(next)) => write!(f, ": {held} → {next}{by}"),
            (Changed::Replaced, _, _) => write!(f, ": replaced{by}"),
            (Changed::Removed, Some(held), _) => write!(f, ": removed {held}{by}"),
            (Changed::Removed, None, _) => write!(f, ": removed{by}"),
            (Changed::Released, _, _) => write!(f, ": released to the project{by}"),
            (Changed::Merged, _, _) => write!(f, ": merged with the project's edits{by}"),
            (Changed::Marked, _, _) => write!(
                f,
                ": merged with the project's edits, which overlap; resolve the marked lines{by}"
            ),
            (Changed::Executable, _, _) => write!(f, ": made executable{by}"),
            (Changed::Forced(cause), _, _) => write!(f, ": forced, {}{by}", value_cause(*cause)),
            (Changed::Conflict(..) | Changed::Refused(_) | Changed::Overlaps, _, _) => {
                let (said, flags) = self.part.conflict_said();
                let by = match self.changed {
                    Changed::Conflict(Cause::Value(_), _) | Changed::Overlaps => by.as_str(),
                    _ => "",
                };
                write!(f, ": conflict, {said}{by}")?;
                match flags {
                    Some(flags) => write!(f, "; {flags}"),
                    None => Ok(()),
                }
            }
        }
    }
}

pub(crate) fn cause(cause: Cause) -> &'static str {
    match cause {
        Cause::Value(cause) => value_cause(cause),
        Cause::Duplicate => "several entries share its key",
        Cause::ScalarParent | Cause::WrongContainerKind => {
            "the file holds something of another kind there that gens did not write"
        }
        Cause::Unhashable => "the current value has no canonical form",
    }
}

pub(crate) fn value_cause(cause: ValueCause) -> &'static str {
    match cause {
        ValueCause::ForeignEdit => "edited since written",
        ValueCause::ForeignDeletion => "deleted since written",
        ValueCause::InnerComment => "holds a comment",
    }
}
