//! The meros targets a declaration and the last state make together.

use std::collections::BTreeMap;
use std::path::Path;

use meros::{Declared, Schema, Target};

use crate::comment::{Comment, Within};
use crate::declaration::{ClaimedFile, ClaimedValues};
use crate::file::{DataFormat, ProjectFile};
use crate::output::Policy;
use crate::state::{Written, WrittenValues};
use crate::sync::SyncError;
use crate::unit::{Container, Keys, UnitSite};
use crate::value::{Undeclarable, Value};

/// Pairs a file's `declared` units with what was last `written` there; a file that is only
/// recorded gets an empty declaration, so the units still gens's are removed. None for a file
/// gens writes no values into, or writes whole.
pub(crate) fn target(
    root: &Path,
    file: &ProjectFile,
    declared: Option<&ClaimedFile>,
    written: Option<&Written>,
) -> Result<Option<Target>, SyncError> {
    let last = match written {
        Some(Written::Values(values)) => Some(values),
        Some(Written::Whole(_)) | None => None,
    };
    let (format, declared) = match (declared, last) {
        (Some(ClaimedFile::Values(declared)), _) => (declared.format, Some(declared)),
        (None, Some(last)) => (last.format, None),
        (Some(ClaimedFile::Whole(_)), _) | (None, None) => return Ok(None),
    };
    let schema = schema(containers(declared, last))?;
    let path = file.under(root);
    let declaration = declared
        .map_or_else(|| Ok(BTreeMap::new()), whole)
        .map_err(|_| SyncError::Undeclarable(path.clone()))?
        .into_iter()
        .map(|(keys, mut declared)| {
            if !format.holds_comments() {
                declared.comments.clear();
            }
            Ok((keys.to_meros()?, declared))
        })
        .collect::<Result<_, SyncError>>()?;
    Ok(Some(Target {
        format: format.meros(),
        file: path,
        schema,
        declaration,
        record: last
            .map(|last| last.record().try_into())
            .transpose()?
            .unwrap_or_default(),
    }))
}

fn schema(containers: BTreeMap<Keys, Container>) -> Result<Schema, SyncError> {
    containers
        .into_iter()
        .map(|(path, container)| Ok((path.to_meros()?, container.identity())))
        .collect()
}

/// The declared units with the tables of each keyed list gathered into it, as meros takes them.
fn whole(claimed: &ClaimedValues) -> Result<BTreeMap<Keys, Declared>, &Undeclarable> {
    let mut whole = BTreeMap::new();
    let mut lists: BTreeMap<&Keys, (Vec<Value>, Vec<Comment>)> = BTreeMap::new();
    for (site, claim) in &claimed.units {
        let value = claim.value.as_ref()?.clone();
        match site {
            UnitSite::Value(keys) => {
                whole.insert(
                    keys.clone(),
                    as_declared(value, claim.policy, &claim.comments),
                );
            }
            UnitSite::Listed(_) => {
                let (tables, comments) = lists.entry(site.keys()).or_default();
                let index = Within::Index(tables.len());
                comments.extend(claim.comments.iter().cloned().map(|comment| Comment {
                    within: [index.clone()].into_iter().chain(comment.within).collect(),
                    ..comment
                }));
                tables.push(value);
            }
        }
    }
    whole.extend(lists.into_iter().map(|(keys, (tables, comments))| {
        let list = as_declared(Value::List(tables), Policy::Enforce, &comments);
        (keys.clone(), list)
    }));
    Ok(whole)
}

fn as_declared(value: Value, policy: Policy, comments: &[Comment]) -> Declared {
    Declared {
        value: value.into(),
        policy: policy.into(),
        comments: comments.iter().cloned().map(Into::into).collect(),
    }
}

/// How a file is written that gens writes values into, or wrote some last.
pub(crate) fn format(
    declared: Option<&ClaimedValues>,
    last: Option<&WrittenValues>,
) -> Option<DataFormat> {
    let declared = declared.map(|declared| declared.format);
    declared.or_else(|| last.map(|last| last.format))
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
