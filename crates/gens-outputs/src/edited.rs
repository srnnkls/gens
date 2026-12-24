//! What gens declares and what files hold, as meros takes and gives it.

use meros::{Slot as MerosSlot, Value as Edited, Within as MerosWithin};

use crate::comment::{Comment, Slot, Within};
use crate::output::Policy;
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
