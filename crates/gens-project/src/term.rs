//! The values gens writes into a project's `gens.ncl`.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry as Slot;
use std::fmt;

use serde_json::Number;

use crate::nickel::{field_name, string, tag_name};
use crate::path::FieldPath;

/// A value `gens.ncl` sets.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    /// `null`.
    Null,
    /// A boolean.
    Boolean(bool),
    /// A number.
    Number(Number),
    /// A string.
    Text(String),
    /// An array.
    Array(Vec<Self>),
    /// A record.
    Record(BTreeMap<String, Self>),
    /// An enum tag, with its data where it holds any.
    Variant(String, Option<Box<Self>>),
    /// An expression as someone wrote it.
    Source(String),
}

impl From<serde_json::Value> for Term {
    fn from(data: serde_json::Value) -> Self {
        match data {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(boolean) => Self::Boolean(boolean),
            serde_json::Value::Number(number) => Self::Number(number),
            serde_json::Value::String(text) => Self::Text(text),
            serde_json::Value::Array(items) => {
                Self::Array(items.into_iter().map(Self::from).collect())
            }
            serde_json::Value::Object(fields) => Self::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| (name, value.into()))
                    .collect(),
            ),
        }
    }
}

/// A value a file holds that Nickel cannot write: a number that is none, or endless.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwritable;

impl TryFrom<meros::Value> for Term {
    type Error = Unwritable;

    fn try_from(held: meros::Value) -> Result<Self, Unwritable> {
        Ok(match held {
            meros::Value::Null => Self::Null,
            meros::Value::Boolean(boolean) => Self::Boolean(boolean),
            meros::Value::Integer(number) => Self::Number(number.into()),
            meros::Value::BigInteger(digits) => {
                Self::Number(digits.parse().map_err(|_| Unwritable)?)
            }
            meros::Value::Float(number) => {
                Self::Number(Number::from_f64(number).ok_or(Unwritable)?)
            }
            meros::Value::String(text) => Self::Text(text),
            meros::Value::Datetime(datetime) => Self::Text(datetime.as_str().to_owned()),
            meros::Value::List(items) => Self::Array(
                items
                    .into_iter()
                    .map(Self::try_from)
                    .collect::<Result<_, _>>()?,
            ),
            meros::Value::Map(fields) => Self::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| Ok((name, value.try_into()?)))
                    .collect::<Result<_, _>>()?,
            ),
        })
    }
}

/// How a record or an array is laid out.
#[derive(Clone, Copy)]
enum Layout {
    /// All on one line, as in a message.
    Line,
    /// One field or element per line, indented this deep.
    Lines(usize),
}

impl Layout {
    fn inner(self) -> Self {
        match self {
            Self::Line => Self::Line,
            Self::Lines(depth) => Self::Lines(depth + 1),
        }
    }
}

impl Term {
    /// The term as `gens.ncl` holds it, a record or an array over several lines.
    #[must_use]
    pub fn lines(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Layout::Lines(0));
        out
    }

    fn write(&self, out: &mut String, layout: Layout) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Boolean(boolean) => out.push_str(if *boolean { "true" } else { "false" }),
            Self::Number(number) => out.push_str(&digits(number)),
            Self::Text(text) => out.push_str(&string(text)),
            Self::Source(source) => out.push_str(source),
            Self::Array(elements) => {
                let elements = elements.iter().map(|element| (None, element));
                enclose(out, layout, ['[', ']'], elements);
            }
            Self::Record(fields) => {
                let fields = fields
                    .iter()
                    .map(|(name, value)| (Some(name.as_str()), value));
                enclose(out, layout, ['{', '}'], fields);
            }
            Self::Variant(tag, data) => {
                out.push('\'');
                out.push_str(&tag_name(tag));
                match data.as_deref() {
                    None => {}
                    Some(data @ (Self::Record(_) | Self::Array(_) | Self::Text(_))) => {
                        out.push(' ');
                        data.write(out, layout);
                    }
                    Some(
                        data @ (Self::Null
                        | Self::Boolean(_)
                        | Self::Number(_)
                        | Self::Variant(..)
                        | Self::Source(_)),
                    ) => {
                        out.push_str(" (");
                        data.write(out, layout);
                        out.push(')');
                    }
                }
            }
        }
    }
}

fn digits(number: &Number) -> String {
    match (number.as_i64(), number.as_u64(), number.as_f64()) {
        (Some(integer), _, _) => integer.to_string(),
        (None, Some(integer), _) => integer.to_string(),
        (None, None, Some(0.0)) => "0".to_owned(),
        (None, None, Some(float)) => float.to_string(),
        (None, None, None) => number.to_string(),
    }
}

fn enclose<'a>(
    out: &mut String,
    layout: Layout,
    [open, close]: [char; 2],
    items: impl ExactSizeIterator<Item = (Option<&'a str>, &'a Term)>,
) {
    out.push(open);
    if items.len() == 0 {
        out.push(close);
        return;
    }
    for (index, (name, value)) in items.enumerate() {
        match layout {
            Layout::Line => out.push_str(if index == 0 { " " } else { ", " }),
            Layout::Lines(depth) => start_line(out, depth + 1),
        }
        if let Some(name) = name {
            out.push_str(&field_name(name));
            out.push_str(" = ");
        }
        value.write(out, layout.inner());
        match layout {
            Layout::Line => {}
            Layout::Lines(_) => out.push(','),
        }
    }
    match layout {
        Layout::Line => out.push(' '),
        Layout::Lines(depth) => start_line(out, depth),
    }
    out.push(close);
}

fn start_line(out: &mut String, depth: usize) {
    out.push('\n');
    out.push_str(&"  ".repeat(depth));
}

/// On one line.
impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        self.write(&mut out, Layout::Line);
        f.write_str(&out)
    }
}

/// The values one record of `gens.ncl` sets, none inside another.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings(BTreeMap<String, Setting>);

#[derive(Debug, Clone, PartialEq)]
enum Setting {
    Value(Term),
    Within(Settings),
}

/// A path set already, or inside another value set, or around one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlaps;

impl Settings {
    /// Sets the value at a path.
    ///
    /// # Errors
    /// The path is set already, or lies inside a value set, or around one.
    pub fn set(&mut self, path: FieldPath, value: Term) -> Result<(), Overlaps> {
        let (name, inner) = path.split_first();
        match (self.0.entry(name), inner) {
            (Slot::Vacant(slot), None) => {
                slot.insert(Setting::Value(value));
                Ok(())
            }
            (Slot::Vacant(slot), Some(inner)) => {
                let mut settings = Self::default();
                settings.set(inner, value)?;
                slot.insert(Setting::Within(settings));
                Ok(())
            }
            (Slot::Occupied(mut slot), Some(inner)) => match slot.get_mut() {
                Setting::Within(settings) => settings.set(inner, value),
                Setting::Value(_) => Err(Overlaps),
            },
            (Slot::Occupied(_), None) => Err(Overlaps),
        }
    }

    /// Whether nothing is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn record(&self) -> Term {
        let field = |(name, setting): (&String, &Setting)| {
            let value = match setting {
                Setting::Value(value) => value.clone(),
                Setting::Within(settings) => settings.record(),
            };
            (name.clone(), value)
        };
        Term::Record(self.0.iter().map(field).collect())
    }
}

/// The record, one field per line.
impl fmt::Display for Settings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.record().lines())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn path(text: &str) -> FieldPath {
        text.parse().unwrap()
    }

    #[test]
    fn a_term_in_a_message_stays_on_one_line() {
        let term = Term::Variant(
            "Mit".to_owned(),
            Some(Box::new(
                json!({ "holder": "Ada \"%{x}\"\n", "years": [2024, 2025], "own url": null })
                    .into(),
            )),
        );
        assert_eq!(
            term.to_string(),
            r#"'Mit { holder = "Ada \"\%{x}\"\n", "own url" = null, years = [ 2024, 2025 ] }"#
        );
    }

    #[test]
    fn a_variants_data_is_parenthesized_unless_it_is_enclosed_already() {
        let holding = |data: Term| Term::Variant("Port".to_owned(), Some(Box::new(data)));
        assert_eq!(holding(json!(80).into()).to_string(), "'Port (80)");
        assert_eq!(holding(json!("http").into()).to_string(), "'Port \"http\"");
        assert_eq!(
            holding(Term::Source("80 + 1".to_owned())).to_string(),
            "'Port (80 + 1)"
        );
        assert_eq!(
            holding(Term::Variant("in".to_owned(), None)).to_string(),
            "'Port ('in)"
        );
    }

    #[test]
    fn a_number_is_written_in_full() {
        for (number, written) in [
            (json!(-3), "-3"),
            (json!(u64::MAX), "18446744073709551615"),
            (json!(1.5), "1.5"),
            (json!(2.0), "2"),
            (json!(-0.0), "0"),
            (json!(1e21), "1000000000000000000000"),
        ] {
            assert_eq!(Term::from(number).to_string(), written);
        }
    }

    #[test]
    fn a_value_a_file_holds_is_written_as_nickel_reads_it() {
        let held = |value: meros::Value| Term::try_from(value).map(|term| term.to_string());
        let date = meros::Datetime::parse("1979-05-27").unwrap();
        let table = [
            ("on".to_owned(), meros::Value::Datetime(date)),
            ("rate".to_owned(), meros::Value::Float(2.0)),
        ];
        assert_eq!(
            held(meros::Value::Map(table.into())).as_deref(),
            Ok(r#"{ on = "1979-05-27", rate = 2 }"#)
        );
        let endless = meros::Value::List(vec![meros::Value::Float(f64::INFINITY)]);
        assert_eq!(held(endless), Err(Unwritable));
    }

    #[test]
    fn settings_share_the_records_around_them() {
        let mut settings = Settings::default();
        settings
            .set(path("rust.lints.todo"), json!("deny").into())
            .unwrap();
        settings
            .set(path("rust.msrv"), json!("1.90").into())
            .unwrap();
        settings.set(path("deny"), json!([]).into()).unwrap();
        settings
            .set(
                path("rust.lints.my group"),
                json!({ "level": "warn" }).into(),
            )
            .unwrap();
        assert_eq!(
            settings.to_string(),
            r#"{
  deny = [],
  rust = {
    lints = {
      "my group" = {
        level = "warn",
      },
      todo = "deny",
    },
    msrv = "1.90",
  },
}"#
        );
    }

    #[test]
    fn no_value_is_set_inside_another() {
        let mut settings = Settings::default();
        settings
            .set(path("rust.lints"), json!({ "todo": "deny" }).into())
            .unwrap();
        let before = settings.clone();
        for inside in ["rust.lints", "rust.lints.todo", "rust.lints.other", "rust"] {
            assert_eq!(
                settings.set(path(inside), json!(1).into()),
                Err(Overlaps),
                "{inside}"
            );
        }
        assert_eq!(settings, before);
    }
}
