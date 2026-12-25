//! What a declaration and the last state together ask of one file.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::comment::{Comment, Within};
use crate::declaration::{ClaimedFile, ClaimedValues};
use crate::file::{DataFormat, ProjectFile};
use crate::output::Policy;
use crate::record::Record;
use crate::state::{Written, WrittenValues};
use crate::unit::{Container, Keys, UnitSite};
use crate::value::{Undeclarable, Value};

/// The values to plan in one file.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The file.
    pub file: ProjectFile,
    /// How it is written.
    pub format: DataFormat,
    /// The tables and lists whose members gens owns one by one.
    pub containers: BTreeMap<Keys, Container>,
    /// The values it is to hold, a keyed list with its tables in it.
    pub declared: BTreeMap<Keys, Declared>,
    /// What gens wrote last into it.
    pub record: Record,
}

/// A value a file is to hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    /// The value.
    pub value: Value,
    /// Whether gens keeps it or only seeds it.
    pub policy: Policy,
    /// The comments beside it.
    pub comments: Vec<Comment>,
}

/// A file that cannot hold what a package declares for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwritable(pub ProjectFile);

/// A file gens writes values into: those declared now, and those gens wrote last.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ValuesFile<'a> {
    file: &'a ProjectFile,
    format: DataFormat,
    pub(crate) claimed: Option<&'a ClaimedValues>,
    pub(crate) last: Option<&'a WrittenValues>,
}

impl<'a> ValuesFile<'a> {
    /// None for a file gens writes nothing into, or writes whole.
    pub(crate) fn of(
        file: &'a ProjectFile,
        declared: Option<&'a ClaimedFile>,
        written: Option<&'a Written>,
    ) -> Option<Self> {
        let last = match written {
            Some(Written::Values(values)) => Some(values),
            Some(Written::Whole(_)) | None => None,
        };
        let (format, claimed) = match (declared, last) {
            (Some(ClaimedFile::Values(declared)), _) => (declared.format, Some(declared)),
            (None, Some(last)) => (last.format, None),
            (Some(ClaimedFile::Whole(_)), _) | (None, None) => return None,
        };
        Some(Self {
            file,
            format,
            claimed,
            last,
        })
    }

    /// The values to plan in it: none where nothing is declared now, so those still gens's go.
    pub(crate) fn target(self) -> Result<Target, Unwritable> {
        let mut declared = self
            .claimed
            .map_or_else(|| Ok(BTreeMap::new()), whole)
            .map_err(|_| Unwritable(self.file.clone()))?;
        if !self.format.holds_comments() {
            for declared in declared.values_mut() {
                declared.comments.clear();
            }
        }
        Ok(Target {
            file: self.file.clone(),
            format: self.format,
            containers: self
                .claimed
                .map_or_default(|claimed| claimed.containers.clone()),
            declared,
            record: self.last.map_or_default(WrittenValues::record),
        })
    }
}

/// The declared units with the tables of each keyed list gathered into it.
fn whole(claimed: &ClaimedValues) -> Result<BTreeMap<Keys, Declared>, &Undeclarable> {
    let mut whole = BTreeMap::new();
    let mut lists: BTreeMap<&Keys, (Vec<Value>, Vec<Comment>)> = BTreeMap::new();
    for (site, claim) in &claimed.units {
        let value = claim.value.as_ref()?.clone();
        match site {
            UnitSite::Value(keys) => {
                let declared = Declared {
                    value,
                    policy: claim.policy,
                    comments: claim.comments.clone(),
                };
                whole.insert(keys.clone(), declared);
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
        let list = Declared {
            value: Value::List(tables),
            policy: Policy::Enforce,
            comments,
        };
        (keys.clone(), list)
    }));
    Ok(whole)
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
