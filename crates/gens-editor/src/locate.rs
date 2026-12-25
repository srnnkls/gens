//! The keys a position in a data file lies under, read from the file's own syntax.

use std::ops::Range;

use gens_outputs::{DataFormat, quoted};
use jsonc_parser::ast::Value as Json;
use jsonc_parser::common::Ranged;
use saphyr_parser::{Event, Parser, ScalarStyle};

/// One step on the way to a position, and the bytes it is written at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) step: Step,
    pub(crate) span: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Key(String),
    /// A scalar element of a list by its value, written as an address writes it: a JSON
    /// string, an integer or a boolean.
    Element(String),
    /// Any other element of a list, by its place in it; only one with a TOML header has a span.
    Item(usize),
}

impl Key {
    fn named(name: &str, span: Range<usize>) -> Self {
        Self {
            step: Step::Key(name.to_owned()),
            span,
        }
    }

    fn item(index: usize, start: usize) -> Self {
        Self {
            step: Step::Item(index),
            span: start..start,
        }
    }
}

/// The steps leading to the innermost entry holding the byte `offset`, outermost first. Empty
/// when the text does not parse or no entry holds the offset.
pub(crate) fn keys_at(format: DataFormat, text: &str, offset: usize) -> Vec<Key> {
    let mut found = Found {
        offset,
        keys: Vec::new(),
    };
    match format {
        DataFormat::Toml => toml(text, &mut found),
        DataFormat::Json | DataFormat::Jsonc => json(text, &mut found),
        DataFormat::Yaml => yaml(text, &mut found),
    }
    found.keys
}

/// The deepest entry found so far holding the offset.
struct Found {
    offset: usize,
    keys: Vec<Key>,
}

impl Found {
    /// Notes the entry `keys` lead to, written at `range`.
    fn entry(&mut self, keys: &[Key], range: Range<usize>) {
        if range.contains(&self.offset) && keys.len() > self.keys.len() {
            self.keys = keys.to_vec();
        }
    }

    /// Notes a scalar element of the list `keys` lead to.
    fn element(&mut self, keys: &mut Vec<Key>, literal: Option<String>, span: Range<usize>) {
        if let Some(literal) = literal {
            keys.push(Key {
                step: Step::Element(literal),
                span: span.clone(),
            });
            self.entry(keys, span);
            keys.pop();
        }
    }
}

fn toml(text: &str, found: &mut Found) {
    if let Ok(document) = toml_edit::Document::parse(text) {
        toml_table(document.as_table(), &mut Vec::new(), found);
    }
}

fn toml_table(table: &toml_edit::Table, keys: &mut Vec<Key>, found: &mut Found) {
    for (name, _) in table {
        if let Some((key, item)) = table.get_key_value(name) {
            toml_item(key, item, keys, found);
        }
    }
}

/// A key and its item; a table's header holds the table, its entries lie below it.
fn toml_item(key: &toml_edit::Key, item: &toml_edit::Item, keys: &mut Vec<Key>, found: &mut Found) {
    let span = key.span();
    keys.push(Key::named(key.get(), span.clone().unwrap_or_default()));
    match item {
        toml_edit::Item::Value(value) => {
            if let (Some(key), Some(value)) = (span, value.span()) {
                found.entry(keys, key.start..value.end);
            }
            toml_value(value, keys, found);
        }
        toml_edit::Item::Table(table) => {
            if let Some(header) = table.span() {
                found.entry(keys, header);
            }
            toml_table(table, keys, found);
        }
        toml_edit::Item::ArrayOfTables(tables) => {
            for (index, table) in tables.iter().enumerate() {
                let header = table.span().unwrap_or_default();
                keys.push(Key {
                    step: Step::Item(index),
                    span: header.clone(),
                });
                found.entry(keys, header);
                toml_table(table, keys, found);
                keys.pop();
            }
        }
        toml_edit::Item::None => {}
    }
    keys.pop();
}

/// The entries inside a value: an inline table's, and a list's scalar elements and records.
fn toml_value(value: &toml_edit::Value, keys: &mut Vec<Key>, found: &mut Found) {
    match value {
        toml_edit::Value::InlineTable(table) => {
            for (name, _) in table {
                if let Some((key, item)) = table.get_key_value(name) {
                    toml_item(key, item, keys, found);
                }
            }
        }
        toml_edit::Value::Array(array) => {
            for (index, element) in array.iter().enumerate() {
                let literal = match element {
                    toml_edit::Value::String(text) => Some(quoted(text.value())),
                    toml_edit::Value::Integer(number) => Some(number.value().to_string()),
                    toml_edit::Value::Boolean(flag) => Some(flag.value().to_string()),
                    toml_edit::Value::Float(_)
                    | toml_edit::Value::Datetime(_)
                    | toml_edit::Value::Array(_)
                    | toml_edit::Value::InlineTable(_) => None,
                };
                let span = element.span().unwrap_or_default();
                if literal.is_some() {
                    found.element(keys, literal, span);
                } else {
                    keys.push(Key::item(index, span.start));
                    found.entry(keys, span);
                    toml_value(element, keys, found);
                    keys.pop();
                }
            }
        }
        toml_edit::Value::String(_)
        | toml_edit::Value::Integer(_)
        | toml_edit::Value::Float(_)
        | toml_edit::Value::Boolean(_)
        | toml_edit::Value::Datetime(_) => {}
    }
}

fn json(text: &str, found: &mut Found) {
    let parsed = jsonc_parser::parse_to_ast(
        text,
        &jsonc_parser::CollectOptions::default(),
        &jsonc_parser::ParseOptions::default(),
    );
    if let Some(value) = parsed.ok().and_then(|parsed| parsed.value) {
        json_value(&value, &mut Vec::new(), found);
    }
}

fn json_value(value: &Json<'_>, keys: &mut Vec<Key>, found: &mut Found) {
    match value {
        Json::Object(object) => {
            for property in &object.properties {
                let name = property.name.range();
                keys.push(Key::named(property.name.as_str(), name.start..name.end));
                found.entry(keys, property.range.start..property.range.end);
                json_value(&property.value, keys, found);
                keys.pop();
            }
        }
        Json::Array(array) => {
            for (index, element) in array.elements.iter().enumerate() {
                let literal = match element {
                    Json::StringLit(text) => Some(quoted(&text.value)),
                    Json::NumberLit(number) => number
                        .value
                        .parse::<i64>()
                        .ok()
                        .map(|number| number.to_string()),
                    Json::BooleanLit(flag) => Some(flag.value.to_string()),
                    Json::Object(_) | Json::Array(_) | Json::NullKeyword(_) => None,
                };
                let span = element.range();
                let span = span.start..span.end;
                if literal.is_some() {
                    found.element(keys, literal, span);
                } else {
                    keys.push(Key::item(index, span.start));
                    found.entry(keys, span);
                    json_value(element, keys, found);
                    keys.pop();
                }
            }
        }
        Json::StringLit(_) | Json::NumberLit(_) | Json::BooleanLit(_) | Json::NullKeyword(_) => {}
    }
}

/// A YAML collection being read: a mapping, with the key whose value is being read, or a
/// sequence, with the place of the element being read.
enum Collection {
    Mapping(Option<Key>),
    Sequence(usize),
}

impl Collection {
    /// The step to the collection that starts at the byte `start` inside this one.
    fn step(&self, start: usize) -> Option<Key> {
        match self {
            Self::Mapping(key) => key.clone(),
            Self::Sequence(index) => Some(Key::item(*index, start)),
        }
    }
}

fn yaml(text: &str, found: &mut Found) {
    // saphyr marks positions in characters.
    let bytes: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let byte = |index: usize| bytes.get(index).copied().unwrap_or(text.len());
    let mut open: Vec<Collection> = Vec::new();
    let mut keys: Vec<Key> = Vec::new();
    for event in Parser::new_from_str(text) {
        let Ok((event, span)) = event else {
            return;
        };
        let (start, end) = (byte(span.start.index()), byte(span.end.index()));
        match event {
            Event::Scalar(value, style, ..) => match open.last_mut() {
                Some(Collection::Mapping(slot @ None)) => {
                    *slot = Some(Key::named(&value, start..end));
                }
                Some(Collection::Mapping(slot @ Some(_))) => {
                    if let Some(key) = slot.take() {
                        yaml_entry(&mut keys, key, end, found);
                    }
                }
                Some(Collection::Sequence(index)) => {
                    found.element(&mut keys, Some(yaml_literal(&value, style)), start..end);
                    *index += 1;
                }
                None => {}
            },
            Event::Alias(_) => match open.last_mut() {
                Some(Collection::Mapping(slot)) => {
                    if let Some(key) = slot.take() {
                        yaml_entry(&mut keys, key, end, found);
                    }
                }
                Some(Collection::Sequence(index)) => *index += 1,
                None => {}
            },
            Event::MappingStart(..) => {
                keys.extend(open.last().and_then(|outer| outer.step(start)));
                open.push(Collection::Mapping(None));
            }
            Event::SequenceStart(..) => {
                keys.extend(open.last().and_then(|outer| outer.step(start)));
                open.push(Collection::Sequence(0));
            }
            Event::MappingEnd | Event::SequenceEnd => {
                open.pop();
                let held = match open.last_mut() {
                    Some(Collection::Mapping(slot)) => slot.take().is_some(),
                    Some(Collection::Sequence(index)) => {
                        *index += 1;
                        true
                    }
                    None => false,
                };
                if held && let Some(key) = keys.pop() {
                    yaml_entry(&mut keys, key, end, found);
                }
            }
            Event::Nothing
            | Event::StreamStart
            | Event::StreamEnd
            | Event::DocumentStart(_)
            | Event::DocumentEnd => {}
        }
    }
}

/// A plain scalar reads as YAML's core schema reads it; a quoted one is a string.
fn yaml_literal(value: &str, style: ScalarStyle) -> String {
    let plain = style == ScalarStyle::Plain;
    match value {
        "true" | "false" if plain => value.to_owned(),
        _ => match value.parse::<i64>() {
            Ok(number) if plain => number.to_string(),
            _ => quoted(value),
        },
    }
}

/// Notes the entry `key` names, below `keys`, written up to `end`.
fn yaml_entry(keys: &mut Vec<Key>, key: Key, end: usize, found: &mut Found) {
    let start = key.span.start;
    keys.push(key);
    found.entry(keys, start..end);
    keys.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps at the position of `marker`'s first character in `text`, an element written
    /// in brackets, any other by its place after `#`.
    fn names(format: DataFormat, text: &str, marker: &str) -> Vec<String> {
        let offset = text.find(marker).unwrap_or(usize::MAX);
        keys_at(format, text, offset)
            .into_iter()
            .map(|key| match key.step {
                Step::Key(name) => name,
                Step::Element(literal) => format!("[{literal}]"),
                Step::Item(index) => format!("#{index}"),
            })
            .collect()
    }

    #[test]
    fn toml_entries_lie_under_their_table() {
        let text = "[package]\nname = \"demo\"\n\n[lints.clippy]\ntodo = \"warn\"\n";
        assert_eq!(
            names(DataFormat::Toml, text, "todo"),
            ["lints", "clippy", "todo"]
        );
        assert_eq!(
            names(DataFormat::Toml, text, "\"warn\""),
            ["lints", "clippy", "todo"]
        );
        assert_eq!(
            names(DataFormat::Toml, text, "clippy]"),
            ["lints", "clippy"]
        );
        assert_eq!(names(DataFormat::Toml, text, "\n\n"), Vec::<String>::new());
    }

    #[test]
    fn toml_inline_tables_and_dotted_keys_nest() {
        let text = "pedantic = { level = \"deny\", priority = -1 }\na.b = 1\n";
        assert_eq!(
            names(DataFormat::Toml, text, "priority"),
            ["pedantic", "priority"]
        );
        assert_eq!(names(DataFormat::Toml, text, "b ="), ["a", "b"]);
    }

    #[test]
    fn toml_key_spans_are_where_the_key_is_written() {
        let text = "[tools]\nhk = \"1.2.0\"\n";
        let keys = keys_at(DataFormat::Toml, text, text.find("1.2").unwrap_or(0));
        let spans: Vec<&str> = keys.iter().map(|key| &text[key.span.clone()]).collect();
        assert_eq!(spans, ["tools", "hk"]);
    }

    #[test]
    fn scalar_list_elements_are_steps_by_value() {
        let toml = "[licenses]\nallow = [\"MIT\", \"ISC\"]\nports = [80, 443]\n";
        assert_eq!(
            names(DataFormat::Toml, toml, "\"ISC"),
            ["licenses", "allow", "[\"ISC\"]"]
        );
        assert_eq!(
            names(DataFormat::Toml, toml, "443"),
            ["licenses", "ports", "[443]"]
        );
        assert_eq!(
            names(DataFormat::Toml, toml, "allow"),
            ["licenses", "allow"]
        );
        let json = "{ \"files\": [\"a.rs\", true] }";
        assert_eq!(names(DataFormat::Json, json, "true"), ["files", "[true]"]);
        let yaml = "on:\n  - push\n  - \"8\"\n  - 8\n";
        assert_eq!(names(DataFormat::Yaml, yaml, "push"), ["on", "[\"push\"]"]);
        assert_eq!(names(DataFormat::Yaml, yaml, "\"8"), ["on", "[\"8\"]"]);
        assert_eq!(names(DataFormat::Yaml, yaml, "8\n"), ["on", "[8]"]);
    }

    #[test]
    fn json_properties_nest_through_lists() {
        let text =
            "{\n  // pinned\n  \"tasks\": [{ \"run\": \"cargo test\" }],\n  \"name\": \"demo\"\n}";
        assert_eq!(
            names(DataFormat::Json, text, "cargo"),
            ["tasks", "#0", "run"]
        );
        assert_eq!(names(DataFormat::Json, text, "\"demo\""), ["name"]);
    }

    #[test]
    fn tables_in_a_list_are_steps_by_place() {
        let toml = "[[deny]]\ncrate = \"a\"\n\n[[deny]]\ncrate = \"b\"\n[deny.why]\nid = 1\n";
        assert_eq!(names(DataFormat::Toml, toml, "[[deny"), ["deny", "#0"]);
        assert_eq!(
            names(DataFormat::Toml, toml, "\"b\""),
            ["deny", "#1", "crate"]
        );
        assert_eq!(
            names(DataFormat::Toml, toml, "id"),
            ["deny", "#1", "why", "id"]
        );
        let inline = "deny = [\"x\", { crate = \"a\" }, [1, { b = 2 }]]\n";
        assert_eq!(names(DataFormat::Toml, inline, "{ crate"), ["deny", "#1"]);
        assert_eq!(
            names(DataFormat::Toml, inline, "b ="),
            ["deny", "#2", "#1", "b"]
        );
        let json = "{ \"deny\": [\"x\", { \"crate\": \"a\" }] }";
        assert_eq!(names(DataFormat::Json, json, "{ \"crate"), ["deny", "#1"]);
        assert_eq!(
            names(DataFormat::Json, json, "\"a\""),
            ["deny", "#1", "crate"]
        );
        let yaml = "deny:\n  - &held x\n  - *held\n  - crate: a\n    why: [b]\n  - crate: c\n";
        assert_eq!(
            names(DataFormat::Yaml, yaml, "a\n"),
            ["deny", "#2", "crate"]
        );
        assert_eq!(
            names(DataFormat::Yaml, yaml, "b]"),
            ["deny", "#2", "why", "[\"b\"]"]
        );
        assert_eq!(
            names(DataFormat::Yaml, yaml, "c\n"),
            ["deny", "#3", "crate"]
        );
    }

    #[test]
    fn yaml_keys_nest_through_mappings_and_sequences() {
        let text = "name: ci\njobs:\n  gate:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout\n";
        assert_eq!(
            names(DataFormat::Yaml, text, "ubuntu"),
            ["jobs", "gate", "runs-on"]
        );
        assert_eq!(
            names(DataFormat::Yaml, text, "actions/"),
            ["jobs", "gate", "steps", "#0", "uses"]
        );
        assert_eq!(names(DataFormat::Yaml, text, "ci\n"), ["name"]);
        assert_eq!(names(DataFormat::Yaml, text, "gate"), ["jobs", "gate"]);
    }

    #[test]
    fn yaml_spans_count_bytes_past_wide_characters() {
        let text = "title: \"ünïcödé\"\nmax: 3\n";
        let keys = keys_at(DataFormat::Yaml, text, text.find('3').unwrap_or(0));
        assert_eq!(
            keys.iter()
                .map(|key| &text[key.span.clone()])
                .collect::<Vec<_>>(),
            ["max"]
        );
    }
}
