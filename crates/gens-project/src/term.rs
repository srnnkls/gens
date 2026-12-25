//! The values gens writes into a project's `gens.ncl`.

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry as Slot;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;

use gens_outputs::{Finite, Value};

use crate::nickel::{field_name, string, tag_name};
use crate::path::FieldPath;

/// A value `gens.ncl` sets.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    /// `null`.
    Null,
    /// A boolean.
    Boolean(bool),
    /// A whole number.
    Integer(i128),
    /// Any other number.
    Float(Finite),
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

impl From<Value> for Term {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Boolean(boolean) => Self::Boolean(boolean),
            Value::Integer(number) => Self::Integer(number.get().into()),
            Value::Float(number) => Self::Float(number),
            Value::Text(text) => Self::Text(text),
            Value::List(items) => Self::Array(items.into_iter().map(Self::from).collect()),
            Value::Table(fields) => {
                let fields = fields.into_iter();
                Self::Record(fields.map(|(name, value)| (name, value.into())).collect())
            }
        }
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
            Self::Lines(depth) => Self::Lines(depth.saturating_add(1)),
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
            Self::Integer(number) => out.push_str(&number.to_string()),
            Self::Float(number) => out.push_str(&digits(*number)),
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
                        | Self::Integer(_)
                        | Self::Float(_)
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

fn digits(number: Finite) -> String {
    match number.get() {
        0.0 => "0".to_owned(),
        float => float.to_string(),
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
    let inner = layout.inner();
    for (index, (name, value)) in items.enumerate() {
        match inner {
            Layout::Line => out.push_str(if index == 0 { " " } else { ", " }),
            Layout::Lines(depth) => start_line(out, depth),
        }
        if let Some(name) = name {
            out.push_str(&field_name(name));
            out.push_str(" = ");
        }
        value.write(out, inner);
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
pub struct Settings(BTreeMap<String, Field>);

#[derive(Debug, Clone, PartialEq)]
enum Field {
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
                slot.insert(Field::Value(value));
                Ok(())
            }
            (Slot::Vacant(slot), Some(inner)) => {
                let mut settings = Self::default();
                settings.set(inner, value)?;
                slot.insert(Field::Within(settings));
                Ok(())
            }
            (Slot::Occupied(mut slot), Some(inner)) => match slot.get_mut() {
                Field::Within(settings) => settings.set(inner, value),
                Field::Value(_) => Err(Overlaps),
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
        let field = |(name, setting): (&String, &Field)| {
            let value = match setting {
                Field::Value(value) => value.clone(),
                Field::Within(settings) => settings.record(),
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
    use alloc::vec;

    use gens_outputs::HeldValue;

    use super::*;
    use crate::fixture::{record, text};

    fn path(text: &str) -> FieldPath {
        text.parse().unwrap()
    }

    #[test]
    fn a_term_in_a_message_stays_on_one_line() {
        let term = Term::Variant(
            "Mit".to_owned(),
            Some(Box::new(record([
                ("holder", text("Ada \"%{x}\"\n")),
                (
                    "years",
                    Term::Array(vec![Term::Integer(2024), Term::Integer(2025)]),
                ),
                ("own url", Term::Null),
            ]))),
        );
        assert_eq!(
            term.to_string(),
            r#"'Mit { holder = "Ada \"\%{x}\"\n", "own url" = null, years = [ 2024, 2025 ] }"#
        );
    }

    #[test]
    fn a_variants_data_is_parenthesized_unless_it_is_enclosed_already() {
        let holding = |data: Term| Term::Variant("Port".to_owned(), Some(Box::new(data)));
        assert_eq!(holding(Term::Integer(80)).to_string(), "'Port (80)");
        assert_eq!(holding(text("http")).to_string(), "'Port \"http\"");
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
        let float = |number: f64| Term::Float(number.try_into().unwrap());
        for (number, written) in [
            (Term::Integer(-3), "-3"),
            (Term::Integer(u64::MAX.into()), "18446744073709551615"),
            (float(1.5), "1.5"),
            (float(2.0), "2"),
            (float(-0.0), "0"),
            (float(1e21), "1000000000000000000000"),
        ] {
            assert_eq!(number.to_string(), written);
        }
    }

    #[test]
    fn a_declared_value_is_written_as_nickel_reads_it() {
        let written = |held| Term::from(Value::try_from(held).unwrap()).to_string();
        let number = HeldValue::List(vec![
            HeldValue::Null,
            HeldValue::Float(2.0),
            HeldValue::Float(0.1),
            HeldValue::Integer(-3),
        ]);
        let fields = [
            ("on".to_owned(), HeldValue::Boolean(true)),
            ("rates".to_owned(), number),
            ("own url".to_owned(), HeldValue::Text("a\"b".to_owned())),
        ];
        assert_eq!(
            written(HeldValue::Table(fields.into())),
            r#"{ on = true, "own url" = "a\"b", rates = [ null, 2, 0.1, -3 ] }"#
        );
    }

    #[test]
    fn settings_share_the_records_around_them() {
        let mut settings = Settings::default();
        settings.set(path("rust.lints.todo"), text("deny")).unwrap();
        settings.set(path("rust.msrv"), text("1.90")).unwrap();
        settings.set(path("deny"), Term::Array(vec![])).unwrap();
        settings
            .set(
                path("rust.lints.my group"),
                record([("level", text("warn"))]),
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
            .set(path("rust.lints"), record([("todo", text("deny"))]))
            .unwrap();
        let before = settings.clone();
        for inside in ["rust.lints", "rust.lints.todo", "rust.lints.other", "rust"] {
            assert_eq!(
                settings.set(path(inside), Term::Integer(1)),
                Err(Overlaps),
                "{inside}"
            );
        }
        assert_eq!(settings, before);
    }
}
