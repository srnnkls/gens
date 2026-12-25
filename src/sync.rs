//! Runs a sync: reads the project's files, decides, writes them and records what it wrote.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use gens_editor::{Drafts, Refused};
use gens_formats::{InMemory, Plan, Read};
use gens_nickel::state;
use gens_outputs::{
    Asked, Attempt, Change, Declaration, Ended, Found, HeldFile, HeldValues, Offset, PlannedText,
    ProjectFile, Settle, State, Stop, Sync, SyncStep, TakeStep, Taken, Target, TextHash, TextStep,
    TextWrite, Unwritable, WholeFile, WriteStep, Writes,
};
use gens_registries::{Dir, Pins, RegistryName};

use crate::Result;
use crate::evaluation;
use crate::paths;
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
    let last = state::load(root)?;
    let state = last.clone().unwrap_or_default();
    let sync = Sync::new(&declaration, &state, settle)?;
    let (found, plan) = find(root, sync)?;
    let mut step = sync.planned(found)?;
    let (changes, writes) = loop {
        step = match step {
            SyncStep::LookUp { asked, next } => next.found(&held_values(root, asked)?)?,
            SyncStep::Conflicted { changes, recorded } => {
                if let Some(state) = recorded {
                    store::save(root, last.as_ref(), &state)?;
                }
                let changes = lined(changes);
                let verdict = Verdict::Conflicted;
                return Ok(Ok(Synced { changes, verdict }));
            }
            SyncStep::Ready { changes, next } => break (lined(changes), next),
        }
    };
    let verdict = match action {
        Action::Check if changes.is_empty() => Verdict::Aligned,
        Action::Check => Verdict::Pending,
        Action::Apply => {
            if let Err(stop) = carry_out(root, last.as_ref(), plan, *writes)? {
                return Ok(Err(stop));
            }
            if changes.iter().any(Change::marked) {
                Verdict::Marked
            } else {
                Verdict::Aligned
            }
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

/// Reads and plans the project's files, once the values the flags take are recorded.
fn find(root: &Path, sync: Sync<'_>) -> Result<(Found, Plan)> {
    let settle = sync.settle();
    let (mut targets, unwritable) = sync.targets();
    let mut taken = Vec::new();
    if *settle != Settle::Leave {
        let settled = targets.into_iter().map(|target| take(root, sync, target));
        (targets, taken) = settled.collect::<Result<_>>()?;
    }
    let files = targets.iter().map(|target| &target.file);
    let absent = files
        .filter(|file| fs::symlink_metadata(paths::under(root, file)).is_err())
        .cloned()
        .collect();
    let read = Read::files(root, &targets)?;
    unwritable.map_or(Ok(()), |unwritable| Err(invalid(root, &unwritable)))?;
    let plan = read.plan()?;
    let planned = plan.planned()?;
    let texts = sync.texts().map(|whole| plan_text(root, whole, settle));
    let texts = texts.collect::<Result<_>>()?;
    let found = Found {
        planned,
        texts,
        taken,
        absent,
    };
    Ok((found, plan))
}

/// What is wrong with a declaration for a file that cannot hold it.
pub(crate) fn invalid(root: &Path, Unwritable(file): &Unwritable) -> String {
    let path = paths::under(root, file);
    format!("invalid declaration for {}", path.display())
}

/// Records in a target as gens's what the project's flags take of the values its file holds.
fn take(root: &Path, sync: Sync<'_>, target: Target) -> Result<(Target, Taken)> {
    let path = paths::under(root, &target.file);
    let bytes = gens_files::read(&path).map_err(|_| format!("cannot read {}", path.display()))?;
    let mut step = sync.take(target);
    loop {
        match step {
            TakeStep::Look { target, next } => {
                let file = InMemory::read(root, &target, bytes.as_deref())?;
                let offer = file.offer()?;
                let record = file.adopt(&next.chosen(&offer))?;
                step = next.recorded(&offer, record)?;
            }
            TakeStep::Done { target, taken } => return Ok((target, taken)),
        }
    }
}

/// The values files hold at the units a sync `asked` about.
fn held_values(root: &Path, asked: Vec<Asked>) -> Result<BTreeMap<ProjectFile, HeldValues>> {
    let held = asked.into_iter().map(|asked| {
        let bytes = held(root, &asked.file)?;
        let values = gens_formats::held(asked.format, bytes.as_deref(), &asked.units)?;
        Ok((asked.file, values))
    });
    held.collect()
}

fn plan_text(root: &Path, whole: WholeFile<'_>, settle: &Settle) -> Result<PlannedText> {
    let held = held_file(root, whole.file())?;
    Ok(match whole.decide(held, settle) {
        TextStep::Decided { planned } => planned,
        TextStep::Find { file, wrote, next } => {
            let mut versions = gens_git::versions(root, Path::new(file.as_str()));
            next.found(versions.find(|version| TextHash::of(version) == wrote))
        }
    })
}

/// The bytes a project's file holds, none when it is absent.
fn held(root: &Path, file: &ProjectFile) -> Result<Option<Vec<u8>>> {
    gens_files::read(&paths::under(root, file)).map_err(|error| format!("{file}: {error}").into())
}

/// What the project holds of a file.
pub(crate) fn held_file(root: &Path, file: &ProjectFile) -> Result<Option<HeldFile>> {
    held(root, file)?
        .map(|bytes| {
            let executable = gens_files::executes(&paths::under(root, file))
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
            let bytes = gens_files::read(&paths::under(root, file)).ok().flatten();
            let crowding = gens_outputs::crowding(claimed);
            let held = gens_formats::held(claimed.format, bytes.as_deref(), &crowding)?;
            let refused = gens_outputs::refused(claimed, state.values(file), &held);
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
fn carry_out(
    root: &Path,
    last: Option<&State>,
    plan: Plan,
    writes: Writes<'_>,
) -> Result<Result<(), Stop>> {
    let mut step = writes.carried(plan.apply()?)?;
    let ended = loop {
        step = match step {
            WriteStep::Write {
                file,
                read,
                write,
                next,
            } => {
                let tried = write_text(root, &file, read, &write);
                next.tried(&tried.unwrap_or_else(|why| Attempt::Failed(why.to_string())))?
            }
            WriteStep::Clear { file, next } => {
                next.cleared(remove_empty(root, &file).map_err(|why| why.to_string()))?
            }
            WriteStep::Done { ended } => break ended,
        }
    };
    match ended {
        Ended::Done(state) => Ok(Ok(store::save(root, last, &state)?)),
        Ended::Stopped {
            stop,
            recorded: Some(state),
        } => {
            store::save(root, last, &state)?;
            Ok(Err(stop))
        }
        Ended::Stopped {
            stop,
            recorded: None,
        } => Err(stop.into()),
    }
}

/// Writes a file whole if it still holds what the plan `read`.
fn write_text(
    root: &Path,
    file: &ProjectFile,
    read: Option<TextHash>,
    write: &TextWrite,
) -> std::io::Result<Attempt> {
    let path = paths::under(root, file);
    if gens_files::read(&path)?.as_deref().map(TextHash::of) != read {
        return Ok(Attempt::Changed);
    }
    let executable = match write {
        TextWrite::Text { text, executable } => {
            gens_files::replace(&path, text)?;
            *executable
        }
        TextWrite::Execute => true,
        TextWrite::Remove => {
            gens_files::remove(root, &path)?;
            false
        }
    };
    Ok(match executable.then(|| gens_files::execute(&path)) {
        Some(Err(why)) => Attempt::Unexecutable(why.to_string()),
        Some(Ok(())) | None => Attempt::Written,
    })
}

/// Removes a file that holds nothing.
fn remove_empty(root: &Path, file: &ProjectFile) -> std::io::Result<()> {
    let path = paths::under(root, file);
    match gens_files::read(&path)? {
        Some(bytes) if gens_outputs::holds_nothing(&bytes) => gens_files::remove(root, &path),
        Some(_) | None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_written_only_over_what_the_plan_read() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = ProjectFile::parse("notes.md")?;
        let path = paths::under(root.path(), &file);
        fs::write(&path, "mine")?;
        let text = TextWrite::Text {
            text: "package".to_owned(),
            executable: false,
        };
        let write = |read: &str| {
            write_text(
                root.path(),
                &file,
                Some(TextHash::of(read.as_bytes())),
                &text,
            )
        };
        assert_eq!(write("older")?, Attempt::Changed);
        assert_eq!(fs::read_to_string(&path)?, "mine");
        assert_eq!(write("mine")?, Attempt::Written);
        assert_eq!(fs::read_to_string(&path)?, "package");
        Ok(())
    }
}
