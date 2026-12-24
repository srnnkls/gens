//! What gens declares and what files hold, as meros takes and gives it.

use meros::{
    Entry as MerosEntry, Record as MerosRecord, Scheme, Slot as MerosSlot, UnitKey as MerosKey,
    Value as Edited, Within as MerosWithin,
};

use crate::comment::{Comment, Slot, Within};
use crate::output::Policy;
use crate::record::{Entry, NotAKey, Record, UnitKey};
use crate::unit::{MalformedUnit, UnitPath};
use crate::value::{HeldValue, Value};

impl From<Edited> for HeldValue {
    fn from(held: Edited) -> Self {
        match held {
            Edited::Null => Self::Null,
            Edited::Boolean(boolean) => Self::Boolean(boolean),
            Edited::Integer(number) => Self::Integer(number),
            Edited::BigInteger(digits) => Self::LongInteger(digits),
            Edited::Float(number) => Self::Float(number),
            Edited::String(text) => Self::Text(text),
            Edited::Datetime(date) => Self::Date(date.as_str().to_owned()),
            Edited::List(items) => Self::List(items.into_iter().map(Self::from).collect()),
            Edited::Map(fields) => {
                let fields = fields.into_iter();
                Self::Table(fields.map(|(name, value)| (name, value.into())).collect())
            }
        }
    }
}

impl From<Value> for Edited {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Boolean(boolean) => Self::Boolean(boolean),
            Value::Integer(number) => Self::Integer(number.get()),
            Value::Float(number) => Self::Float(number.get()),
            Value::Text(text) => Self::String(text),
            Value::List(items) => Self::List(items.into_iter().map(Self::from).collect()),
            Value::Table(fields) => {
                let fields = fields.into_iter();
                Self::Map(fields.map(|(name, value)| (name, value.into())).collect())
            }
        }
    }
}

impl From<Policy> for meros::Policy {
    fn from(policy: Policy) -> Self {
        match policy {
            Policy::Enforce => Self::Enforce,
            Policy::Seed => Self::CreateOnly,
        }
    }
}

impl From<Comment> for meros::Comment {
    fn from(comment: Comment) -> Self {
        let within = comment.within.into_iter().map(|step| match step {
            Within::Key(name) => MerosWithin::Key(name),
            Within::Index(index) => MerosWithin::Index(index),
        });
        Self {
            within: within.collect(),
            slot: match comment.slot {
                Slot::Above => MerosSlot::Above,
                Slot::Trailing => MerosSlot::Trailing,
            },
            text: comment.text,
        }
    }
}

impl From<meros::Comment> for Comment {
    fn from(comment: meros::Comment) -> Self {
        let within = comment.within.into_iter().map(|step| match step {
            MerosWithin::Key(name) => Within::Key(name),
            MerosWithin::Index(index) => Within::Index(index),
        });
        Self {
            within: within.collect(),
            slot: match comment.slot {
                MerosSlot::Above => Slot::Above,
                MerosSlot::Trailing => Slot::Trailing,
            },
            text: comment.text,
        }
    }
}

impl TryFrom<&MerosKey> for UnitKey {
    type Error = NotAKey;

    fn try_from(key: &MerosKey) -> Result<Self, NotAKey> {
        key.as_str().parse()
    }
}

impl TryFrom<&UnitKey> for MerosKey {
    type Error = NotAKey;

    fn try_from(key: &UnitKey) -> Result<Self, NotAKey> {
        let text = key.to_string();
        text.clone().try_into().map_err(|_| NotAKey(text))
    }
}

impl TryFrom<&MerosKey> for UnitPath {
    type Error = MalformedUnit;

    fn try_from(key: &MerosKey) -> Result<Self, MalformedUnit> {
        key.as_str().parse()
    }
}

impl From<MerosEntry> for Entry {
    fn from(entry: MerosEntry) -> Self {
        let (hash, policy) = match entry {
            MerosEntry::Owned { hash } => (hash, Policy::Enforce),
            MerosEntry::Seeded { hash } => (hash, Policy::Seed),
        };
        Self {
            hash: hash.into(),
            policy,
        }
    }
}

impl From<Entry> for MerosEntry {
    fn from(entry: Entry) -> Self {
        let hash = entry.hash.into();
        match entry.policy {
            Policy::Enforce => Self::Owned { hash },
            Policy::Seed => Self::Seeded { hash },
        }
    }
}

impl TryFrom<MerosRecord> for Record {
    type Error = NotAKey;

    fn try_from(record: MerosRecord) -> Result<Self, NotAKey> {
        let entries = record.entries.into_iter();
        let comments = record.comments.into_iter();
        Ok(Self {
            entries: entries
                .map(|(key, entry)| Ok(((&key).try_into()?, entry.into())))
                .collect::<Result<_, NotAKey>>()?,
            made: record
                .containers
                .iter()
                .map(UnitKey::try_from)
                .collect::<Result<_, _>>()?,
            comments: comments
                .map(|(key, comments)| {
                    let comments = comments.into_iter().map(Into::into);
                    Ok(((&key).try_into()?, comments.collect()))
                })
                .collect::<Result<_, NotAKey>>()?,
        })
    }
}

impl TryFrom<Record> for MerosRecord {
    type Error = NotAKey;

    fn try_from(record: Record) -> Result<Self, NotAKey> {
        let entries = record.entries.into_iter();
        let comments = record.comments.into_iter();
        Ok(Self {
            scheme: Scheme::Meros1,
            entries: entries
                .map(|(key, entry)| Ok(((&key).try_into()?, entry.into())))
                .collect::<Result<_, NotAKey>>()?,
            containers: record
                .made
                .iter()
                .map(MerosKey::try_from)
                .collect::<Result<_, _>>()?,
            comments: comments
                .map(|(key, comments)| {
                    let comments = comments.into_iter().map(Into::into);
                    Ok(((&key).try_into()?, comments.collect()))
                })
                .collect::<Result<_, NotAKey>>()?,
        })
    }
}
