//! What gens declares, plans and records, as meros takes and gives it.

use std::path::Path;

use gens_outputs::{
    Cause, Comment, Conflict, Container, DataFormat, Declared, Entry, HeldValue, KeyedList, Keys,
    Listed, Outcome, Planned, Policy, ProjectFile, Record, Slot, Target, UnitKey, UnitPath,
    UnitSite, Value, Within,
};
use meros::{Identity, Schema, Scheme, TargetPlan, ValueCause};

use crate::Error;

pub(crate) fn target_to_meros(root: &Path, target: &Target) -> Result<meros::Target, Error> {
    let mut schema = Vec::new();
    for (keys, container) in &target.containers {
        match container {
            Container::Members => schema.push((path(keys)?, Identity::Members)),
            Container::Set => schema.push((path(keys)?, Identity::Set)),
        }
    }
    for list in &target.lists {
        schema.extend(by_field(list)?);
    }
    let declared = target.declared.iter();
    let declaration: Result<meros::Declaration, Error> = declared
        .map(|(keys, declared)| Ok((path(keys)?, declared_to_meros(declared))))
        .collect();
    Ok(meros::Target {
        format: format(target.format),
        file: root.join(target.file.as_str()),
        schema: schema.into_iter().collect(),
        declaration: declaration?,
        record: record_to_meros(&target.record)?,
    })
}

/// The schema that addresses one unit, a table of a keyed list with all its fields.
pub(crate) fn schema_of(unit: &UnitPath) -> Result<Schema, Error> {
    let table = unit.site().and_then(UnitSite::table);
    let mut schema = Vec::new();
    for list in table.map_or_default(Listed::lists) {
        schema.extend(by_field(&list)?);
    }
    match unit {
        UnitPath::Declared(UnitSite::Value(keys)) => schema.push((path(keys)?, Identity::Atomic)),
        UnitPath::Declared(UnitSite::Listed(_)) => {
            schema.pop();
        }
        UnitPath::Declared(UnitSite::Field(_)) => {}
        UnitPath::Element { list, .. } => schema.push((path(list)?, Identity::Set)),
    }
    Ok(schema.into_iter().collect())
}

/// The schema of a keyed list, each field of its tables a unit.
fn by_field(list: &KeyedList) -> Result<[(meros::Path, Identity); 2], Error> {
    let KeyedList { path, by } = list;
    let table = format!("{path}[]");
    Ok([
        (meros::Path::parse(path)?, Identity::Keyed(by.clone())),
        (meros::Path::parse(&table)?, Identity::Members),
    ])
}

pub(crate) fn format(format: DataFormat) -> meros::Format {
    match format {
        DataFormat::Toml => meros::Format::Toml,
        DataFormat::Json | DataFormat::Jsonc => meros::Format::Json,
        DataFormat::Yaml => meros::Format::Yaml,
    }
}

fn path(keys: &Keys) -> Result<meros::Path, Error> {
    Ok(meros::Path::parse(&keys.to_string())?)
}

fn declared_to_meros(declared: &Declared) -> meros::Declared {
    meros::Declared {
        value: value_to_meros(&declared.value),
        policy: match declared.policy {
            Policy::Enforce => meros::Policy::Enforce,
            Policy::Seed => meros::Policy::CreateOnly,
        },
        comments: declared.comments.iter().map(comment_to_meros).collect(),
    }
}

fn value_to_meros(value: &Value) -> meros::Value {
    match value {
        Value::Null => meros::Value::Null,
        Value::Boolean(boolean) => meros::Value::Boolean(*boolean),
        Value::Integer(number) => meros::Value::Integer(number.get()),
        Value::Float(number) => meros::Value::Float(number.get()),
        Value::Text(text) => meros::Value::String(text.clone()),
        Value::List(items) => meros::Value::List(items.iter().map(value_to_meros).collect()),
        Value::Table(fields) => {
            let fields = fields.iter();
            let fields = fields.map(|(name, value)| (name.clone(), value_to_meros(value)));
            meros::Value::Map(fields.collect())
        }
    }
}

pub(crate) fn held_from_meros(held: meros::Value) -> HeldValue {
    match held {
        meros::Value::Null => HeldValue::Null,
        meros::Value::Boolean(boolean) => HeldValue::Boolean(boolean),
        meros::Value::Integer(number) => HeldValue::Integer(number),
        meros::Value::BigInteger(digits) => HeldValue::LongInteger(digits),
        meros::Value::Float(number) => HeldValue::Float(number),
        meros::Value::String(text) => HeldValue::Text(text),
        meros::Value::Datetime(date) => HeldValue::Date(date.as_str().to_owned()),
        meros::Value::List(items) => {
            HeldValue::List(items.into_iter().map(held_from_meros).collect())
        }
        meros::Value::Map(fields) => {
            let fields = fields.into_iter();
            let fields = fields.map(|(name, value)| (name, held_from_meros(value)));
            HeldValue::Table(fields.collect())
        }
    }
}

fn comment_to_meros(comment: &Comment) -> meros::Comment {
    let within = comment.within.iter().map(|step| match step {
        Within::Key(name) => meros::Within::Key(name.clone()),
        Within::Index(index) => meros::Within::Index(*index),
    });
    meros::Comment {
        within: within.collect(),
        slot: match comment.slot {
            Slot::Above => meros::Slot::Above,
            Slot::Trailing => meros::Slot::Trailing,
        },
        text: comment.text.clone(),
    }
}

fn comment_from_meros(comment: &meros::Comment) -> Comment {
    let within = comment.within.iter().map(|step| match step {
        meros::Within::Key(name) => Within::Key(name.clone()),
        meros::Within::Index(index) => Within::Index(*index),
    });
    Comment {
        within: within.collect(),
        slot: match comment.slot {
            meros::Slot::Above => Slot::Above,
            meros::Slot::Trailing => Slot::Trailing,
        },
        text: comment.text.clone(),
    }
}

pub(crate) fn key_from_meros(key: &meros::UnitKey) -> Result<UnitKey, Error> {
    Ok(key.as_str().parse()?)
}

fn key_to_meros(key: &UnitKey) -> Result<meros::UnitKey, Error> {
    let text = key.as_str().to_owned();
    meros::UnitKey::try_from(text).map_err(Error::Unkeyed)
}

fn entry_to_meros(entry: &Entry) -> meros::Entry {
    let hash = entry.hash.into();
    match entry.policy {
        Policy::Enforce => meros::Entry::Owned { hash },
        Policy::Seed => meros::Entry::Seeded { hash },
    }
}

fn entry_from_meros(entry: &meros::Entry) -> Entry {
    let (hash, policy) = match entry {
        meros::Entry::Owned { hash } => (*hash, Policy::Enforce),
        meros::Entry::Seeded { hash } => (*hash, Policy::Seed),
    };
    Entry {
        hash: hash.into(),
        policy,
    }
}

fn record_to_meros(record: &Record) -> Result<meros::Record, Error> {
    let entries = record.entries.iter();
    let comments = record.comments.iter();
    Ok(meros::Record {
        scheme: Scheme::Meros1,
        entries: entries
            .map(|(key, entry)| Ok((key_to_meros(key)?, entry_to_meros(entry))))
            .collect::<Result<_, Error>>()?,
        containers: record
            .made
            .iter()
            .map(key_to_meros)
            .collect::<Result<_, _>>()?,
        comments: comments
            .map(|(key, comments)| {
                let comments = comments.iter().map(comment_to_meros);
                Ok((key_to_meros(key)?, comments.collect()))
            })
            .collect::<Result<_, Error>>()?,
    })
}

pub(crate) fn record_from_meros(record: &meros::Record) -> Result<Record, Error> {
    let entries = record.entries.iter();
    let comments = record.comments.iter();
    Ok(Record {
        entries: entries
            .map(|(key, entry)| Ok((key_from_meros(key)?, entry_from_meros(entry))))
            .collect::<Result<_, Error>>()?,
        made: record
            .containers
            .iter()
            .map(key_from_meros)
            .collect::<Result<_, _>>()?,
        comments: comments
            .map(|(key, comments)| {
                let comments = comments.iter().map(comment_from_meros);
                Ok((key_from_meros(key)?, comments.collect()))
            })
            .collect::<Result<_, Error>>()?,
    })
}

pub(crate) fn planned_from_meros(
    file: &ProjectFile,
    format: DataFormat,
    planned: &TargetPlan,
) -> Result<Planned, Error> {
    let outcomes = planned.outcomes().iter();
    Ok(Planned {
        file: file.clone(),
        format,
        outcomes: outcomes
            .map(|(key, outcome)| Ok((key_from_meros(key)?, outcome_from_meros(outcome)?)))
            .collect::<Result<_, Error>>()?,
        record: record_from_meros(planned.record())?,
    })
}

fn outcome_from_meros(outcome: &meros::Outcome) -> Result<Outcome, Error> {
    Ok(match outcome {
        meros::Outcome::Unchanged => Outcome::Unchanged,
        meros::Outcome::Created => Outcome::Created,
        meros::Outcome::Replaced | meros::Outcome::Forced(_) => Outcome::Replaced,
        meros::Outcome::Removed => Outcome::Removed,
        meros::Outcome::Released => Outcome::Released,
        meros::Outcome::Conflict(conflict) => Outcome::Conflict(Conflict {
            unit: key_from_meros(&conflict.unit)?,
            cause: match conflict.cause {
                meros::Cause::Value(ValueCause::ForeignEdit) => Cause::Another,
                meros::Cause::Value(ValueCause::ForeignDeletion) => Cause::Gone,
                meros::Cause::Value(ValueCause::InnerComment) => Cause::Commented,
                meros::Cause::Duplicate => Cause::Duplicate,
                meros::Cause::ScalarParent | meros::Cause::WrongContainerKind => Cause::Misplaced,
                meros::Cause::Unhashable => Cause::Unhashable,
            },
        }),
    })
}
