//! The sync workflow: declaration and last state in, the changes to the project and the
//! state they leave out.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use meros::{Applied, Cause, Force, Outcome, Plan, Policy, Target, ValueCause};

use crate::Result;
use crate::declaration::Declaration;
use crate::fetch::Pins;
use crate::registry;
use crate::state::{self, State, Written};
use crate::target;
use crate::unit::{Lineage, ProjectFile, Source, UnitPath};

/// What a sync does with its plan: write it, or only report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Apply,
    Check,
}

/// What a sync does with values the project already holds where packages declare units:
/// take them over first, or leave them to conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Existing {
    Adopt,
    Leave,
}

/// A unit the sync changes or cannot change, with the output its value comes from.
#[derive(Debug)]
pub(crate) struct Change {
    file: ProjectFile,
    unit: UnitPath,
    outcome: Outcome,
    lineage: Option<Lineage>,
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
}

/// What a sync did.
#[derive(Debug)]
pub(crate) struct Synced {
    pub(crate) changes: Vec<Change>,
    pub(crate) verdict: Verdict,
}

pub(crate) fn sync(
    root: &Path,
    registries: &BTreeMap<String, PathBuf>,
    action: Action,
    existing: Existing,
) -> Result<Synced> {
    let pins = match action {
        Action::Check => Pins::Locked,
        Action::Apply => Pins::Keep,
    };
    let declaration = Declaration::combine(registry::outputs(root, registries, &pins)?)?;
    let state = state::load(root)?;
    let mut targets = target::targets(root, &declaration, &state)?;
    if existing == Existing::Adopt {
        adopt(root, &mut targets, &declaration)?;
    }
    let plan = meros::plan(&meros::read(targets)?, Force::Off)?;
    let changes = changes(root, &plan, &declaration, &state)?;
    let verdict = verdict(&changes, action);
    if action == Action::Apply && verdict == Verdict::Aligned {
        let written = written(root, meros::apply(plan)?, &declaration, &state)?;
        state::save(root, &written)?;
    }
    Ok(Synced { changes, verdict })
}

/// Takes over, as enforced, every value the files already hold where an output declares a unit.
fn adopt(root: &Path, targets: &mut [Target], declaration: &Declaration) -> Result<()> {
    let snapshot = meros::read(targets.to_vec())?;
    for target in targets {
        let file = ProjectFile::within(root, &target.file)?;
        target.record = meros::adopt(&snapshot, &target.file, |unit, _| {
            declaration
                .lineage(&file, &UnitPath::recorded(unit))
                .map(|_| Policy::Enforce)
        })?;
    }
    Ok(())
}

/// Every unit the plan does not leave unchanged.
fn changes(
    root: &Path,
    plan: &Plan,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Change>> {
    let mut changes = Vec::new();
    for target in plan.targets() {
        let file = ProjectFile::within(root, target.file())?;
        for (unit, outcome) in target.outcomes() {
            if *outcome == Outcome::Unchanged {
                continue;
            }
            let unit = UnitPath::recorded(unit);
            changes.push(Change {
                lineage: lineage(&file, &unit, declaration, state),
                file: file.clone(),
                unit,
                outcome: outcome.clone(),
            });
        }
    }
    Ok(changes)
}

fn verdict(changes: &[Change], action: Action) -> Verdict {
    if changes
        .iter()
        .any(|change| matches!(change.outcome, Outcome::Conflict(_)))
    {
        Verdict::Conflicted
    } else if action == Action::Check && !changes.is_empty() {
        Verdict::Pending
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

/// The state an applied plan leaves: per file still holding owned units, its record, the
/// lineage of each unit, and the containers they lie in.
fn written(
    root: &Path,
    applied: Applied,
    declaration: &Declaration,
    before: &State,
) -> Result<State> {
    applied
        .targets
        .into_iter()
        .filter(|target| !target.record.entries.is_empty())
        .map(|target| {
            let file = ProjectFile::within(root, &target.file)?;
            let containers = target::containers(declaration.file(&file), before.get(&file));
            let lineages: Vec<(UnitPath, Lineage)> = target
                .record
                .entries
                .keys()
                .map(UnitPath::recorded)
                .filter_map(|unit| {
                    let lineage = lineage(&file, &unit, declaration, before)?;
                    Some((unit, lineage))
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
            let written = Written {
                record: target.record,
                registries,
                origins: lineages
                    .into_iter()
                    .map(|(unit, lineage)| (unit, lineage.origin))
                    .collect(),
                sources,
                containers,
            };
            Ok((file, written))
        })
        .collect()
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let origin = self
            .lineage
            .as_ref()
            .map_or_else(|| "unknown".to_owned(), Lineage::to_string);
        write!(
            f,
            "{}#{}: {} ← {origin}",
            self.file,
            self.unit,
            described(&self.outcome)
        )
    }
}

fn described(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Unchanged => "unchanged".to_owned(),
        Outcome::Created => "created".to_owned(),
        Outcome::Replaced => "replaced".to_owned(),
        Outcome::Removed => "removed".to_owned(),
        Outcome::Released => "released".to_owned(),
        Outcome::Forced(cause) => format!("forced, {}", value_cause(*cause)),
        Outcome::Conflict(conflict) => format!("conflict, {}", cause(conflict.cause)),
    }
}

fn cause(cause: Cause) -> &'static str {
    match cause {
        Cause::Value(cause) => value_cause(cause),
        Cause::Duplicate => "several entries share its key",
        Cause::ScalarParent => "a parent is not a table",
        Cause::WrongContainerKind => "its container is the wrong kind",
        Cause::Unhashable => "the current value has no canonical form",
    }
}

fn value_cause(cause: ValueCause) -> &'static str {
    match cause {
        ValueCause::ForeignEdit => "edited since written",
        ValueCause::ForeignDeletion => "deleted since written",
        ValueCause::InnerComment => "holds a comment",
    }
}
