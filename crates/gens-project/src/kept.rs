//! The values a project holds that `gens.ncl` keeps where a package declares others.

use std::fmt;

use gens_outputs::{Address, HeldValue, Value};

use crate::path::FieldPath;
use crate::term::{Settings, Term};

/// A value a project's file holds that gens did not write.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// The unit, or the file written whole.
    pub address: Address,
    /// Where the package defines the value it declares there.
    pub at: FieldPath,
    /// What the file holds.
    pub value: Term,
}

/// A value `gens.ncl` keeps as an override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    address: Address,
    at: FieldPath,
}

impl Kept {
    /// The unit kept, or the file written whole.
    #[must_use]
    pub fn address(&self) -> &Address {
        &self.address
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: kept in gens.ncl as {}", self.address, self.at)
    }
}

/// The value `gens.ncl` sets to keep one a file holds, none for one Nickel cannot write.
#[must_use]
pub fn kept_value(held: HeldValue) -> Option<Term> {
    Value::try_from(dates_as_text(held)).ok().map(Term::from)
}

fn dates_as_text(held: HeldValue) -> HeldValue {
    match held {
        HeldValue::Date(date) => HeldValue::Text(date),
        HeldValue::List(items) => HeldValue::List(items.into_iter().map(dates_as_text).collect()),
        HeldValue::Table(fields) => {
            let fields = fields.into_iter();
            HeldValue::Table(
                fields
                    .map(|(name, value)| (name, dates_as_text(value)))
                    .collect(),
            )
        }
        HeldValue::Null
        | HeldValue::Boolean(_)
        | HeldValue::Integer(_)
        | HeldValue::LongInteger(_)
        | HeldValue::Float(_)
        | HeldValue::Text(_) => held,
    }
}

/// The values `gens.ncl` can keep, and the record overriding each where its package defines it.
/// Of two that one field defines, the first is kept.
#[must_use]
pub fn keep(held: impl IntoIterator<Item = Held>) -> (Vec<Kept>, Settings) {
    let mut settings = Settings::default();
    let mut kept = Vec::new();
    for Held { address, at, value } in held {
        if settings.set(at.clone(), value).is_ok() {
            kept.push(Kept { address, at });
        }
    }
    (kept, settings)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_held_value_is_kept_as_nickel_writes_it() {
        let kept = |held| kept_value(held).map(|term| term.to_string());
        let list = |held| HeldValue::List(vec![HeldValue::Null, held]);
        let table = |held| HeldValue::Table([("rate".to_owned(), list(held))].into());
        for (held, written) in [
            (HeldValue::Float(2.0), "2"),
            (HeldValue::Integer(-3), "-3"),
            (HeldValue::Text("on".to_owned()), "\"on\""),
            (HeldValue::Date("07:32:00".to_owned()), "\"07:32:00\""),
        ] {
            let written = format!("{{ rate = [ null, {written} ] }}");
            assert_eq!(kept(table(held)), Some(written));
        }
        for held in [
            HeldValue::Float(f64::INFINITY),
            HeldValue::Integer(i64::MAX),
            HeldValue::LongInteger("9223372036854775808".to_owned()),
        ] {
            assert_eq!(kept(table(held)), None);
        }
    }

    #[test]
    fn one_field_keeps_the_first_of_its_values() {
        let held = |address: &str, at: &str, value: serde_json::Value| Held {
            address: address.parse().unwrap(),
            at: at.parse().unwrap(),
            value: value.into(),
        };
        let (kept, settings) = keep([
            held("a.toml#width", "format.width", json!(100)),
            held("b.toml#width", "format.width", json!(120)),
            held("NOTES.md", "format.my notes", json!("mine\n")),
        ]);
        let kept: Vec<String> = kept.iter().map(Kept::to_string).collect();
        assert_eq!(
            kept,
            [
                "a.toml#width: kept in gens.ncl as format.width",
                r#"NOTES.md: kept in gens.ncl as format."my notes""#,
            ]
        );
        assert_eq!(
            settings.to_string(),
            "{\n  format = {\n    \"my notes\" = \"mine\\n\",\n    width = 100,\n  },\n}"
        );
    }
}
