//! What a declaration and the last state together ask of one file.

use alloc::borrow::ToOwned as _;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::comment::{Comment, Within};
use crate::declaration::{ClaimedFile, ClaimedValues};
use crate::file::{DataFormat, ProjectFile};
use crate::output::Policy;
use crate::record::Record;
use crate::state::{Written, WrittenValues};
use crate::unit::{Container, Keys, UnitSite};
use crate::value::{Unfit, Value};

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

/// A table of a keyed list, with the comments in it.
#[derive(Debug, Default)]
struct Table {
    fields: BTreeMap<String, Value>,
    comments: Vec<Comment>,
}

/// The declared units with the tables of each keyed list gathered into it.
fn whole(claimed: &ClaimedValues) -> Result<BTreeMap<Keys, Declared>, Unfit> {
    let mut whole = BTreeMap::new();
    let mut lists = BTreeMap::<&Keys, BTreeMap<String, Table>>::new();
    for (site, claim) in &claimed.units {
        let value = claim.value.as_ref().map_err(|value| value.why)?.clone();
        let comments = claim.comments.iter().cloned();
        match site {
            UnitSite::Value(keys) => {
                let declared = Declared {
                    value,
                    policy: claim.policy,
                    comments: comments.collect(),
                };
                whole.insert(keys.clone(), declared);
            }
            UnitSite::Listed(listed) => {
                let tables = lists.entry(site.keys()).or_default();
                let table = tables.entry(listed.selector()).or_default();
                let id = Value::try_from(&listed.id())?;
                table.fields.insert(listed.key().to_owned(), id);
                table.comments.extend(comments);
            }
            UnitSite::Field(field) => {
                let tables = lists.entry(site.keys()).or_default();
                let table = tables.entry(field.table().selector()).or_default();
                table.fields.insert(field.name().to_owned(), value);
                let name = Within::Key(field.name().to_owned());
                table
                    .comments
                    .extend(comments.map(|comment| comment.inside(name.clone())));
            }
        }
    }
    whole.extend(
        lists
            .into_iter()
            .map(|(keys, tables)| (keys.clone(), listed(tables))),
    );
    Ok(whole)
}

/// The keyed list of the `tables`.
fn listed(tables: BTreeMap<String, Table>) -> Declared {
    let mut comments = Vec::new();
    let tables = tables.into_values().enumerate().map(|(index, table)| {
        let inside = table.comments.into_iter();
        comments.extend(inside.map(|comment| comment.inside(Within::Index(index))));
        Value::Table(table.fields)
    });
    Declared {
        value: Value::List(tables.collect()),
        policy: Policy::Enforce,
        comments,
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
