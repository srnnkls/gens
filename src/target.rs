//! The meros targets a declaration and the last state make together.

#![forbid(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use meros::{Comment, Declared, Policy, Schema, Target, Value, Within};

use crate::Result;
use crate::declaration::{ClaimedFile, Declaration};
use crate::state::{State, Written};
use crate::unit::{Container, Keys, ProjectFile, UnitSite};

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
            let schema = schema(containers(declared, last))?;
            let declaration = declared
                .map_or_else(BTreeMap::new, whole)
                .into_iter()
                .map(|(keys, mut declared)| {
                    if !file.holds_comments() {
                        declared.comments.clear();
                    }
                    Ok((keys.to_meros()?, declared))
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

fn schema(containers: BTreeMap<Keys, Container>) -> Result<Schema> {
    containers
        .into_iter()
        .map(|(path, container)| Ok((path.to_meros()?, container.identity())))
        .collect()
}

/// The declared units with the tables of each keyed list gathered into it, as meros takes them.
fn whole(claimed: &ClaimedFile) -> BTreeMap<Keys, Declared> {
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
    declared: Option<&ClaimedFile>,
    last: Option<&Written>,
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
