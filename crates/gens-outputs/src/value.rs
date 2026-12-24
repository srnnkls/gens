//! The values packages declare, and those a project's files hold.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// A value a package declares, which every data file holds as it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// None.
    Null,
    /// A boolean.
    Boolean(bool),
    /// A whole number.
    Integer(Integer),
    /// Any other number.
    Float(Finite),
    /// A string.
    Text(String),
    /// A list.
    List(Vec<Self>),
    /// Values by their names.
    Table(BTreeMap<String, Self>),
}

/// A whole number that a float holds exactly: none beyond 2^53, on either side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Integer(i64);

/// A float that is a number, and not an endless one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finite(f64);

/// A value a file holds, which a package may be unable to declare.
#[derive(Debug, Clone, PartialEq)]
pub enum HeldValue {
    /// None.
    Null,
    /// A boolean.
    Boolean(bool),
    /// A whole number.
    Integer(i64),
    /// A whole number too large for an `i64`, by its digits.
    LongInteger(String),
    /// Any other number.
    Float(f64),
    /// A string.
    Text(String),
    /// A date, a time or both, as TOML writes them.
    Date(String),
    /// A list.
    List(Vec<Self>),
    /// Values by their names.
    Table(BTreeMap<String, Self>),
}

/// Why a package can declare no such value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unfit {
    /// It holds a whole number beyond 2^53.
    #[error("gens writes no integer beyond 2^53")]
    LargeInteger,
    /// It holds an infinity, or a float that is no number.
    #[error("gens writes neither NaN nor an infinity")]
    NotFinite,
    /// It holds a date or a time.
    #[error("Nickel has no dates")]
    Date,
}

/// A value no package can declare.
#[derive(Debug, Clone, PartialEq)]
pub struct Undeclarable {
    /// The value.
    pub held: HeldValue,
    /// Why.
    pub why: Unfit,
}

impl Integer {
    const LARGEST: u64 = 1 << 53;

    /// The number.
    #[must_use]
    pub fn get(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for Integer {
    type Error = Unfit;

    fn try_from(number: i64) -> Result<Self, Unfit> {
        if number.unsigned_abs() <= Self::LARGEST {
            Ok(Self(number))
        } else {
            Err(Unfit::LargeInteger)
        }
    }
}

impl Finite {
    /// The number.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for Finite {
    type Error = Unfit;

    fn try_from(number: f64) -> Result<Self, Unfit> {
        if number.is_finite() {
            Ok(Self(number))
        } else {
            Err(Unfit::NotFinite)
        }
    }
}

impl TryFrom<&HeldValue> for Value {
    type Error = Unfit;

    fn try_from(held: &HeldValue) -> Result<Self, Unfit> {
        Ok(match held {
            HeldValue::Null => Self::Null,
            HeldValue::Boolean(boolean) => Self::Boolean(*boolean),
            HeldValue::Integer(number) => Self::Integer((*number).try_into()?),
            HeldValue::LongInteger(_) => return Err(Unfit::LargeInteger),
            HeldValue::Float(number) => Self::Float((*number).try_into()?),
            HeldValue::Text(text) => Self::Text(text.clone()),
            HeldValue::Date(_) => return Err(Unfit::Date),
            HeldValue::List(items) => {
                Self::List(items.iter().map(Self::try_from).collect::<Result<_, _>>()?)
            }
            HeldValue::Table(fields) => {
                let fields = fields.iter();
                Self::Table(
                    fields
                        .map(|(name, value)| Ok((name.clone(), value.try_into()?)))
                        .collect::<Result<_, _>>()?,
                )
            }
        })
    }
}

impl TryFrom<HeldValue> for Value {
    type Error = Undeclarable;

    fn try_from(held: HeldValue) -> Result<Self, Undeclarable> {
        Self::try_from(&held).map_err(|why| Undeclarable { held, why })
    }
}

impl From<Value> for HeldValue {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Boolean(boolean) => Self::Boolean(boolean),
            Value::Integer(number) => Self::Integer(number.get()),
            Value::Float(number) => Self::Float(number.get()),
            Value::Text(text) => Self::Text(text),
            Value::List(items) => Self::List(items.into_iter().map(Self::from).collect()),
            Value::Table(fields) => {
                let fields = fields.into_iter();
                Self::Table(fields.map(|(name, value)| (name, value.into())).collect())
            }
        }
    }
}

impl From<Result<Value, Undeclarable>> for HeldValue {
    fn from(value: Result<Value, Undeclarable>) -> Self {
        value.map_or_else(|undeclarable| undeclarable.held, Self::from)
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned as _;
    use alloc::vec;

    use super::*;

    #[test]
    fn a_package_declares_the_numbers_every_file_holds() {
        let largest = 9_007_199_254_740_992;
        for number in [0, 1, -1, largest, -largest] {
            assert_eq!(Integer::try_from(number).map(Integer::get), Ok(number));
        }
        for number in [largest + 1, -largest - 1, i64::MAX, i64::MIN] {
            assert_eq!(Integer::try_from(number), Err(Unfit::LargeInteger));
        }
        for number in [0.0, -0.5, 1e20, f64::MAX, f64::MIN_POSITIVE] {
            assert_eq!(Finite::try_from(number).map(Finite::get), Ok(number));
        }
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Finite::try_from(number), Err(Unfit::NotFinite));
        }
    }

    #[test]
    fn a_held_value_is_declared_unless_something_in_it_cannot_be() {
        let table =
            |inner| HeldValue::Table([("a".to_owned(), HeldValue::List(vec![inner]))].into());
        for inner in [
            HeldValue::Null,
            HeldValue::Boolean(true),
            HeldValue::Integer(-3),
            HeldValue::Float(1.0),
            HeldValue::Text("1979-05-27".to_owned()),
        ] {
            let held = table(inner);
            assert_eq!(Value::try_from(held.clone()).map(HeldValue::from), Ok(held));
        }
        for (inner, why) in [
            (HeldValue::Integer(i64::MAX), Unfit::LargeInteger),
            (HeldValue::LongInteger("9".repeat(20)), Unfit::LargeInteger),
            (HeldValue::Float(f64::INFINITY), Unfit::NotFinite),
            (HeldValue::Date("1979-05-27".to_owned()), Unfit::Date),
        ] {
            let held = table(inner);
            let undeclarable = Undeclarable {
                held: held.clone(),
                why,
            };
            assert_eq!(Value::try_from(held), Err(undeclarable));
        }
    }
}
