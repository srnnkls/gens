//! The meros targets a declaration and the last state make together.

use std::collections::BTreeMap;
use std::path::Path;

use meros::{Comment, Declared, Policy, Schema, Target, Value, Within};

use crate::declaration::{ClaimedFile, ClaimedValues};
use crate::file::{DataFormat, ProjectFile};
use crate::state::{Written, WrittenValues};
use crate::sync::SyncError;
use crate::unit::{Container, Keys, UnitSite};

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
    let declaration = declared
        .map_or_else(BTreeMap::new, whole)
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
        file: file.under(root),
        schema,
        declaration,
        record: last
            .map(WrittenValues::record)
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
