//! The meros targets a declaration and the last state make together.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use meros::{Schema, Target};

use crate::Result;
use crate::declaration::{ClaimedFile, Declaration};
use crate::state::{State, Written};
use crate::unit::{Container, ProjectFile, UnitPath};

/// Pairs each file's declared units with what was last written there; a file that is only
/// recorded gets an empty declaration, so the units still mine are removed. Files written whole
/// are left to [`crate::text`].
pub(crate) fn targets(
    root: &Path,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Target>> {
    let files: BTreeSet<&ProjectFile> = declaration.files().chain(state.files()).collect();
    files
        .into_iter()
        .filter(|file| match declaration.file(file) {
            Some(_) => declaration.text_lineage(file).is_none(),
            None => state.get(file).is_some_and(|last| last.text.is_none()),
        })
        .map(|file| {
            let declared = declaration.file(file);
            let last = state.get(file);
            let schema = containers(declared, last)
                .into_iter()
                .map(|(path, container)| Ok((path.to_meros()?, container.identity())))
                .collect::<Result<Schema>>()?;
            let declaration = declared
                .into_iter()
                .flat_map(|declared| &declared.units)
                .map(|(unit, claim)| {
                    let mut declared = claim.declared.clone();
                    if !file.holds_comments() {
                        declared.comments.clear();
                    }
                    Ok((unit.to_meros()?, declared))
                })
                .collect::<Result<_>>()?;
            Ok(Target {
                format: file.format()?,
                file: file.under(root),
                schema,
                declaration,
                record: last.map_or_default(|last| last.record.clone()),
            })
        })
        .collect()
}

/// The containers of one file: those declared now, and those last written that no declared
/// unit has since taken over whole.
pub(crate) fn containers(
    declared: Option<&ClaimedFile>,
    last: Option<&Written>,
) -> BTreeMap<UnitPath, Container> {
    let mut containers = last.map_or_default(|last| last.containers.clone());
    if let Some(declared) = declared {
        containers.retain(|path, _| !declared.units.keys().any(|unit| unit.covers(path)));
        containers.extend(declared.containers.clone());
    }
    containers
}
