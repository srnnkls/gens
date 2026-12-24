//! Runs a sync: reads the project's files, decides, writes them and records what it wrote.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::Path;

use gens_editor::Refused;
use gens_nickel::state;
use gens_outputs::{
    Change, Decided, Declaration, Ended, Found, HeldFile, Offset, PlannedText, ProjectFile, Settle,
    State, Stop, Sync, TextDecision, TextHash, TextStep, WholeFile, Writes,
};
use gens_registries::{Dir, Pins, RegistryName};
use meros::{Force, Plan, ReadError};

use crate::Result;
use crate::evaluation::{self, Drafts};
use crate::store;
use crate::trace;

/// What a sync does with its plan: write it, or only report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Apply,
    Check,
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

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failed {
    /// The state records other files as gens's, which `gens.ncl` has to go on declaring.
    #[error(transparent)]
    Recorded(Stop),
    #[error(transparent)]
    Unrecorded(#[from] Box<dyn Error>),
}

pub(crate) fn sync(
    root: &Path,
    registries: &BTreeMap<RegistryName, Dir>,
    action: Action,
    settle: &Settle,
) -> Result<Synced, Failed> {
    run(root, registries, action, settle)?.map_err(Failed::Recorded)
}

fn run(
    root: &Path,
    registries: &BTreeMap<RegistryName, Dir>,
    action: Action,
    settle: &Settle,
) -> Result<Result<Synced, Stop>> {
    let pins = match action {
        Action::Check => Pins::Locked,
        Action::Apply => Pins::Keep,
    };
    let declaration = evaluation::declaration(root, registries, pins, &Drafts::new())?;
    let state = state::load(root)?;
    let sync = Sync::new(root, &declaration, &state, settle)?;
    let found = find(root, sync)?;
    let (changes, verdict) = match sync.decide(found)? {
        Decided::Conflicted { changes, recorded } => {
            if let Some(state) = recorded {
                store::save(root, &state)?;
            }
            (lined(changes), Verdict::Conflicted)
        }
        Decided::Ready { changes, writes } => {
            let changes = lined(changes);
            let verdict = match action {
                Action::Check if changes.is_empty() => Verdict::Aligned,
                Action::Check => Verdict::Pending,
                Action::Apply => {
                    if let Err(stop) = carry_out(root, *writes)? {
                        return Ok(Err(stop));
                    }
                    if changes.iter().any(Change::marked) {
                        Verdict::Marked
                    } else {
                        Verdict::Aligned
                    }
                }
            };
            (changes, verdict)
        }
    };
    Ok(Ok(Synced { changes, verdict }))
}

fn lined(changes: Vec<Change<Offset>>) -> Vec<Change> {
    let sources = changes.iter().flat_map(Change::sources);
    let texts = trace::texts(sources, &Drafts::new());
    let changes = changes.into_iter();
    changes.map(|change| change.lined(&texts)).collect()
}

/// Reads what the project's files hold, once the values the flags take are recorded.
fn find(root: &Path, sync: Sync<'_>) -> Result<Found> {
    let settle = sync.settle();
    let mut targets = sync.targets()?;
    let mut taken = Vec::new();
    if *settle != Settle::Leave {
        for target in &mut targets {
            let bytes = gens_files::read(&target.file).map_err(|source| ReadError::Io {
                file: target.file.clone(),
                source,
            })?;
            let (settled, from) = sync.take(target.clone(), bytes.as_deref())?;
            *target = settled;
            taken.push(from);
        }
    }
    let absent = targets
        .iter()
        .filter(|target| fs::symlink_metadata(&target.file).is_err())
        .map(|target| ProjectFile::within(root, &target.file))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let plan = meros::plan(&meros::read(targets)?, &Force::Off)?;
    let texts = sync.texts().map(|whole| plan_text(root, whole, settle));
    let texts = texts.collect::<Result<_>>()?;
    Ok(Found {
        held: held_values(root, &plan)?,
        plan,
        texts,
        taken,
        absent,
    })
}

/// The bytes of the files a plan writes values into.
fn held_values(root: &Path, plan: &Plan) -> Result<BTreeMap<ProjectFile, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for target in plan.targets() {
        let file = ProjectFile::within(root, target.file())?;
        if let Some(bytes) = held(root, &file)? {
            files.insert(file, bytes);
        }
    }
    Ok(files)
}

fn plan_text(root: &Path, whole: WholeFile<'_>, settle: &Settle) -> Result<PlannedText> {
    let held = held_file(root, whole.file())?;
    Ok(match whole.decide(held, settle) {
        TextStep::Decided(planned) => planned,
        TextStep::Lost(lost) => {
            let mut versions = gens_git::versions(root, lost.file().as_path());
            let text = versions.find(|version| lost.is(version));
            lost.found(text)
        }
    })
}

/// The bytes a project's file holds, none when it is absent.
fn held(root: &Path, file: &ProjectFile) -> Result<Option<Vec<u8>>> {
    gens_files::read(&file.under(root)).map_err(|error| format!("{file}: {error}").into())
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

/// The units layouts refuse to write now, and why; a file that cannot be read crowds none.
pub(crate) fn refusals(
    root: &Path,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Refused>> {
    let mut refusals = Vec::new();
    for file in declaration.files() {
        if let Some(claimed) = declaration.values(file)
            && !claimed.refused.is_empty()
        {
            let bytes = gens_files::read(&file.under(root)).ok().flatten();
            let refused = gens_outputs::refused(claimed, state.values(file), bytes.as_deref())?;
            refusals.extend(refused.into_iter().map(|(unit, reason)| Refused {
                file: file.clone(),
                unit,
                reason: reason.to_owned(),
            }));
        }
    }
    Ok(refusals)
}

/// Writes what a sync planned and records it, up to a write that fails; the inner error is one
/// after which the state records other files.
fn carry_out(root: &Path, writes: Writes<'_>) -> Result<Result<(), Stop>> {
    let Writes {
        plan,
        texts,
        records,
    } = writes;
    let mut carried = records.values(meros::apply(plan))?;
    (carried.texts, carried.stopped) = write_texts(root, texts, carried.stopped);
    for file in records.emptied(&carried) {
        if let Err(why) = remove_empty(root, &file) {
            carried.values.remove(&file);
            carried
                .stopped
                .get_or_insert_with(|| Stop::at(file.clone(), &why));
        }
    }
    match records.ended(carried)? {
        Ended::Done(state) => Ok(Ok(store::save(root, &state)?)),
        Ended::Stopped {
            stop,
            recorded: Some(state),
        } => {
            store::save(root, &state)?;
            Ok(Err(stop))
        }
        Ended::Stopped {
            stop,
            recorded: None,
        } => Err(stop.into()),
    }
}

/// Removes a file that holds nothing.
fn remove_empty(root: &Path, file: &ProjectFile) -> std::io::Result<()> {
    let path = file.under(root);
    match gens_files::read(&path)? {
        Some(bytes) if gens_outputs::holds_nothing(&bytes) => gens_files::remove(root, &path),
        Some(_) | None => Ok(()),
    }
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
