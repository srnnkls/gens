//! The sync workflow: declaration and last state in, the changes to the project and the
//! state they leave out.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use meros::{Applied, Cause, Force, Outcome, Plan, Policy, Target, ValueCause};

use crate::Result;
use crate::declaration::Declaration;
use crate::fetch::Pins;
use crate::nickel::Nickel;
use crate::registry;
use crate::state::{self, State, Written};
use crate::target;
use crate::text;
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

/// A unit, or a file written whole, that the sync changes or cannot change, with the output its
/// value comes from.
#[derive(Debug)]
pub(crate) struct Change {
    file: ProjectFile,
    unit: Option<UnitPath>,
    changed: Changed,
    lineage: Option<Lineage>,
}

impl Change {
    /// A unit, or a file written whole, the project set outside gens where a package's entry
    /// declares another value, with where that value is defined.
    pub(crate) fn foreign(&self) -> Option<(&ProjectFile, Option<&UnitPath>, &Lineage)> {
        match (&self.changed, &self.lineage) {
            (Changed::Conflict(Cause::Value(ValueCause::ForeignEdit), false), Some(lineage))
                if lineage.source == Source::Registry =>
            {
                Some((&self.file, self.unit.as_ref(), lineage))
            }
            _ => None,
        }
    }

    /// Whether the sync left the unit or file as it is.
    pub(crate) fn left(&self) -> bool {
        matches!(self.changed, Changed::Conflict(..) | Changed::Refused(_))
    }
}

/// What a sync does to a unit or a file written whole, when it does anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Changed {
    Created,
    Replaced,
    Removed,
    Released,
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
    switched(&declaration, &state)?;
    let mut targets = target::targets(root, &declaration, &state)?;
    if existing == Existing::Adopt {
        adopt(root, &mut targets, &declaration)?;
    }
    let absent = targets
        .iter()
        .filter(|target| fs::symlink_metadata(&target.file).is_err())
        .map(|target| ProjectFile::within(root, &target.file))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let plan = meros::plan(&meros::read(targets)?, Force::Off)?;
    let texts = text::plan(root, &declaration, &state, existing)?;
    let mut changes = changes(root, &plan, &declaration, &state)?;
    changes.extend(texts.iter().filter_map(|planned| {
        Some(Change {
            file: planned.file.clone(),
            unit: None,
            changed: planned.changed.clone()?,
            lineage: declaration
                .text_lineage(&planned.file)
                .or_else(|| state.get(&planned.file)?.text_lineage()),
        })
    }));
    let refused = refused(root, &declaration, &state)?;
    changes.retain(|change| {
        !refused
            .iter()
            .any(|(file, unit, _)| change.file == **file && change.unit.as_ref() == Some(*unit))
    });
    changes.extend(refused.into_iter().map(|(file, unit, reason)| Change {
        file: file.clone(),
        unit: Some(unit.clone()),
        changed: Changed::Refused(reason.to_owned()),
        lineage: declaration.lineage(file, unit),
    }));
    changes.sort_by(|change, other| change.file.cmp(&other.file));
    let verdict = verdict(&changes, action);
    if action == Action::Apply && verdict == Verdict::Aligned {
        let applied = meros::apply(plan)?;
        text::apply(root, &texts)?;
        let mut written = written(root, applied, &declaration, &state, &absent)?;
        for planned in texts {
            let Some(text) = planned.written else {
                continue;
            };
            let registries = declaration
                .text_lineage(&planned.file)
                .and_then(|lineage| Some((text.origin.package().to_owned(), lineage.registry?)))
                .into_iter()
                .collect();
            let file = Written {
                text: Some(text),
                registries,
                ..Written::default()
            };
            written.insert(planned.file, file);
        }
        state::save(root, &written)?;
    }
    Ok(Synced { changes, verdict })
}

/// Fails for a file an output now writes whole that gens wrote values into, or the other way
/// round: the two would write one file in one sync.
fn switched(declaration: &Declaration, state: &State) -> Result<()> {
    for file in declaration.files() {
        let whole = declaration.text_lineage(file).is_some();
        let Some(written) = state.get(file) else {
            continue;
        };
        let before = written.text.is_some();
        if whole != before && (before || !written.record.entries.is_empty()) {
            return Err(format!(
                "{file}: switches between values and a whole file; sync once without it first"
            )
            .into());
        }
    }
    Ok(())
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

/// The units a layout refuses to write now, and why: a crowded refusal holds while the table
/// holding the unit holds a value gens did not write.
fn refused<'a>(
    root: &Path,
    declaration: &'a Declaration,
    state: &State,
) -> Result<Vec<(&'a ProjectFile, &'a UnitPath, &'a str)>> {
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
    unit: &UnitPath,
    state: &State,
) -> Result<bool> {
    let path = file.under(root);
    let Some(mut parents) = unit.keys() else {
        return Ok(false);
    };
    parents.pop();
    if !path.is_file() {
        return Ok(false);
    }
    let Some(table) = nickel.data_at(&path, &parents)? else {
        return Ok(false);
    };
    let Some(parent) = parents.split_first().map(|(first, rest)| {
        rest.iter()
            .fold(UnitPath::top(first), |path, key| path.child(key))
    }) else {
        return Ok(false);
    };
    let recorded: Vec<UnitPath> = state
        .get(file)
        .into_iter()
        .flat_map(|written| written.record.entries.keys().map(UnitPath::recorded))
        .collect();
    let mut leaves = Vec::new();
    leaves_of(parent, &table, &mut leaves);
    Ok(leaves
        .iter()
        .any(|leaf| leaf != unit && !recorded.iter().any(|written| written.covers(leaf))))
}

/// The paths of a value's leaves: what is not a table.
fn leaves_of(path: UnitPath, value: &serde_json::Value, into: &mut Vec<UnitPath>) {
    match value.as_object() {
        Some(table) => {
            for (key, value) in table {
                leaves_of(path.child(key), value, into);
            }
        }
        None => into.push(path),
    }
}

/// Every unit the plan does not leave unchanged.
fn changes(
    root: &Path,
    plan: &Plan,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Change>> {
    let mut reported = Vec::new();
    for target in plan.targets() {
        let file = ProjectFile::within(root, target.file())?;
        let entries = state.get(&file).map(|written| &written.record.entries);
        for (key, outcome) in target.outcomes() {
            let recorded = entries.is_some_and(|entries| entries.contains_key(key));
            let Some(changed) = Changed::of(outcome, recorded) else {
                continue;
            };
            let unit = UnitPath::recorded(key);
            reported.push(Change {
                lineage: lineage(&file, &unit, declaration, state),
                file: file.clone(),
                unit: Some(unit),
                changed,
            });
        }
    }
    Ok(reported)
}

fn verdict(changes: &[Change], action: Action) -> Verdict {
    if changes
        .iter()
        .any(|change| matches!(change.changed, Changed::Conflict(..) | Changed::Refused(_)))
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
/// lineage of each unit, and the containers they lie in. A file gens created that it no longer
/// writes into is removed once empty.
fn written(
    root: &Path,
    applied: Applied,
    declaration: &Declaration,
    before: &State,
    absent: &BTreeSet<ProjectFile>,
) -> Result<State> {
    let mut state = State::default();
    for target in applied.targets {
        let file = ProjectFile::within(root, &target.file)?;
        let created =
            absent.contains(&file) || before.get(&file).is_some_and(|written| written.created);
        if target.record.entries.is_empty() {
            if created {
                remove_empty(root, &target.file)?;
            }
            continue;
        }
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
            text: None,
            created,
        };
        state.insert(file, written);
    }
    Ok(state)
}

/// Removes a file holding nothing: no value, no comment.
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
        let origin = self
            .lineage
            .as_ref()
            .map_or_else(|| "unknown".to_owned(), Lineage::to_string);
        write!(f, "{}", self.file)?;
        if let Some(unit) = &self.unit {
            write!(f, "#{unit}")?;
        }
        write!(f, ": {} ← {origin}", described(&self.changed))
    }
}

fn described(changed: &Changed) -> String {
    match changed {
        Changed::Created => "created".to_owned(),
        Changed::Replaced => "replaced".to_owned(),
        Changed::Removed => "removed".to_owned(),
        Changed::Released => "released".to_owned(),
        Changed::Forced(cause) => format!("forced, {}", value_cause(*cause)),
        Changed::Conflict(Cause::Value(ValueCause::ForeignEdit), false) => {
            "conflict, set outside gens; --adopt takes it over".to_owned()
        }
        Changed::Conflict(conflict, _) => format!("conflict, {}", cause(*conflict)),
        Changed::Refused(reason) => format!("conflict, {reason}"),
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
