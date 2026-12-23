//! The meros targets a declaration and the last state make together.

#![forbid(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gens_outputs::{
    ClaimedFile, ClaimedValues, Container, Declaration, Keys, ProjectFile, State, UnitSite,
    WrittenValues,
};
use meros::{Comment, Declared, Policy, Schema, Target, Value, Within};

use crate::Result;

/// Pairs each file's declared units with what was last written there; a file that is only
/// recorded gets an empty declaration, so the units still mine are removed. Files written whole
/// are left to [`crate::outputs`].
pub(crate) fn targets(
    root: &Path,
    declaration: &Declaration,
    state: &State,
) -> Result<Vec<Target>> {
    let recorded = state.iter().map(|(file, _)| file);
    let files: BTreeSet<&ProjectFile> = declaration.files().chain(recorded).collect();
    files
        .into_iter()
        .filter_map(|file| {
            let last = state.values(file);
            match (declaration.file(file), last) {
                (Some(ClaimedFile::Values(declared)), last) => {
                    Some((file, declared.format, Some(declared), last))
                }
                (None, Some(last)) => Some((file, last.format, None, Some(last))),
                (Some(ClaimedFile::Whole(_)), _) | (None, None) => None,
            }
        })
        .map(|(file, format, declared, last)| {
            let schema = schema(containers(declared, last))?;
            let declaration = declared
                .map_or_else(BTreeMap::new, whole)
                .into_iter()
                .map(|(keys, mut declared)| {
                    if !format.holds_comments() {
                        declared.comments.clear();
                    }
                    Ok((keys.to_meros()?, declared))
                })
                .collect::<Result<_>>()?;
            Ok(Target {
                format: format.meros(),
                file: file.under(root),
                schema,
                declaration,
                record: last.map_or_default(|last| last.record.clone()),
            })
        })
        .collect()
}

fn schema(containers: BTreeMap<Keys, Container>) -> Result<Schema> {
    containers
        .into_iter()
        .map(|(path, container)| Ok((path.to_meros()?, container.identity())))
        .collect()
}

/// The declared units with the tables of each keyed list gathered into it, as meros takes them.
fn whole(claimed: &ClaimedValues) -> BTreeMap<Keys, Declared> {
    let mut whole = BTreeMap::new();
    let mut lists: BTreeMap<&Keys, (Vec<Value>, Vec<Comment>)> = BTreeMap::new();
    for (site, claim) in &claimed.units {
        let declared = claim.declared.clone();
        match site {
            UnitSite::Value(keys) => {
                whole.insert(keys.clone(), declared);
            }
            UnitSite::Listed(_) => {
                let (tables, comments) = lists.entry(site.keys()).or_default();
                let index = Within::Index(tables.len());
                comments.extend(declared.comments.into_iter().map(|comment| Comment {
                    within: [index.clone()].into_iter().chain(comment.within).collect(),
                    ..comment
                }));
                tables.push(declared.value);
            }
        }
    }
    whole.extend(lists.into_iter().map(|(keys, (tables, comments))| {
        let list = Declared {
            value: Value::List(tables),
            policy: Policy::Enforce,
            comments,
        };
        (keys.clone(), list)
    }));
    whole
}

/// The containers of one file: those declared now, and those last written that lie neither at
/// nor inside a value or a list declared now.
pub(crate) fn containers(
    declared: Option<&ClaimedValues>,
    last: Option<&WrittenValues>,
) -> BTreeMap<Keys, Container> {
    let mut containers = last.map_or_default(|last| last.containers.clone());
    if let Some(declared) = declared {
        let lists = declared
            .containers
            .iter()
            .filter(|(_, container)| **container != Container::Members)
            .map(|(path, _)| path);
        let taken: Vec<&Keys> = declared
            .units
            .keys()
            .map(UnitSite::keys)
            .chain(lists)
            .collect();
        containers.retain(|path, _| !taken.iter().any(|keys| keys.covers(path)));
        containers.extend(declared.containers.clone());
    }
    containers
}
