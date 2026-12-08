//! The keys a position in a data file lies under, read from the file's own syntax.

use std::ops::Range;

use jsonc_parser::common::Ranged;
use meros::Format;
use saphyr_parser::{Event, Parser, ScalarStyle};

/// One step on the way to a position, and the bytes it is written at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) step: Step,
    pub(crate) span: Range<usize>,
}

/// A key, or a scalar element of a list by its value, written as a meros selector literal:
/// a JSON string, an integer or a boolean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Key(String),
    Element(String),
}

impl Key {
    fn named(name: &str, span: Range<usize>) -> Self {
        Self {
            step: Step::Key(name.to_owned()),
            span,
        }
    }
}

/// The steps leading to the innermost entry holding the byte `offset`, outermost first; keys
/// inside a list's records follow the list's own. Empty when the text does not parse or no
/// entry holds the offset.
pub(crate) fn keys_at(format: Format, text: &str, offset: usize) -> Vec<Key> {
    let mut found = Found {
        offset,
        keys: Vec::new(),
    };
    match format {
        Format::Toml => toml(text, &mut found),
        Format::Json => json(text, &mut found),
        Format::Yaml => yaml(text, &mut found),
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

fn string_literal(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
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
            for table in tables {
                if let Some(header) = table.span() {
                    found.entry(keys, header);
                }
                toml_table(table, keys, found);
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
            for element in array {
                let literal = match element {
                    toml_edit::Value::String(text) => Some(string_literal(text.value())),
                    toml_edit::Value::Integer(number) => Some(number.value().to_string()),
                    toml_edit::Value::Boolean(flag) => Some(flag.value().to_string()),
                    _ => None,
                };
                match element.span() {
                    Some(span) if literal.is_some() => found.element(keys, literal, span),
                    _ => toml_value(element, keys, found),
                }
            }
        }
        _ => {}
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

fn json_value(value: &jsonc_parser::ast::Value<'_>, keys: &mut Vec<Key>, found: &mut Found) {
    match value {
        jsonc_parser::ast::Value::Object(object) => {
            for property in &object.properties {
                let name = property.name.range();
                keys.push(Key::named(property.name.as_str(), name.start..name.end));
                found.entry(keys, property.range.start..property.range.end);
                json_value(&property.value, keys, found);
                keys.pop();
            }
        }
        jsonc_parser::ast::Value::Array(array) => {
            for element in &array.elements {
                let literal = match element {
                    jsonc_parser::ast::Value::StringLit(text) => Some(string_literal(&text.value)),
                    jsonc_parser::ast::Value::NumberLit(number) => number
                        .value
                        .parse::<i64>()
                        .ok()
                        .map(|number| number.to_string()),
                    jsonc_parser::ast::Value::BooleanLit(flag) => Some(flag.value.to_string()),
                    _ => None,
                };
                if literal.is_some() {
                    let span = element.range();
                    found.element(keys, literal, span.start..span.end);
                } else {
                    json_value(element, keys, found);
                }
            }
        }
        _ => {}
    }
}

/// A YAML collection being read: a mapping, with the key whose value is being read, or a
/// sequence.
enum Collection {
    Mapping(Option<Key>),
    Sequence,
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
                Some(Collection::Sequence) => {
                    found.element(&mut keys, Some(yaml_literal(&value, style)), start..end);
                }
                None => {}
            },
            Event::Alias(_) => {
                if let Some(Collection::Mapping(slot @ Some(_))) = open.last_mut()
                    && let Some(key) = slot.take()
                {
                    yaml_entry(&mut keys, key, end, found);
                }
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if let Some(Collection::Mapping(Some(key))) = open.last() {
                    keys.push(key.clone());
                }
                open.push(match event {
                    Event::MappingStart(..) => Collection::Mapping(None),
                    _ => Collection::Sequence,
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                open.pop();
                if let Some(Collection::Mapping(slot @ Some(_))) = open.last_mut()
                    && let Some(key) = slot.take()
                {
                    keys.pop();
                    yaml_entry(&mut keys, key, end, found);
                }
            }
            _ => {}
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
            _ => string_literal(value),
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
    /// in brackets.
    fn names(format: Format, text: &str, marker: &str) -> Vec<String> {
        let offset = text.find(marker).unwrap_or(usize::MAX);
        keys_at(format, text, offset)
            .into_iter()
            .map(|key| match key.step {
                Step::Key(name) => name,
                Step::Element(literal) => format!("[{literal}]"),
            })
            .collect()
    }

    #[test]
    fn toml_entries_lie_under_their_table() {
        let text = "[package]\nname = \"demo\"\n\n[lints.clippy]\ntodo = \"warn\"\n";
        assert_eq!(
            names(Format::Toml, text, "todo"),
            ["lints", "clippy", "todo"]
        );
        assert_eq!(
            names(Format::Toml, text, "\"warn\""),
            ["lints", "clippy", "todo"]
        );
        assert_eq!(names(Format::Toml, text, "clippy]"), ["lints", "clippy"]);
        assert_eq!(names(Format::Toml, text, "\n\n"), Vec::<String>::new());
    }

    #[test]
    fn toml_inline_tables_and_dotted_keys_nest() {
        let text = "pedantic = { level = \"deny\", priority = -1 }\na.b = 1\n";
        assert_eq!(
            names(Format::Toml, text, "priority"),
            ["pedantic", "priority"]
        );
        assert_eq!(names(Format::Toml, text, "b ="), ["a", "b"]);
    }

    #[test]
    fn toml_key_spans_are_where_the_key_is_written() {
        let text = "[tools]\nhk = \"1.2.0\"\n";
        let keys = keys_at(Format::Toml, text, text.find("1.2").unwrap_or(0));
        let spans: Vec<&str> = keys.iter().map(|key| &text[key.span.clone()]).collect();
        assert_eq!(spans, ["tools", "hk"]);
    }

    #[test]
    fn scalar_list_elements_are_steps_by_value() {
        let toml = "[licenses]\nallow = [\"MIT\", \"ISC\"]\nports = [80, 443]\n";
        assert_eq!(
            names(Format::Toml, toml, "\"ISC"),
            ["licenses", "allow", "[\"ISC\"]"]
        );
        assert_eq!(
            names(Format::Toml, toml, "443"),
            ["licenses", "ports", "[443]"]
        );
        assert_eq!(names(Format::Toml, toml, "allow"), ["licenses", "allow"]);
        let json = "{ \"files\": [\"a.rs\", true] }";
        assert_eq!(names(Format::Json, json, "true"), ["files", "[true]"]);
        let yaml = "on:\n  - push\n  - \"8\"\n  - 8\n";
        assert_eq!(names(Format::Yaml, yaml, "push"), ["on", "[\"push\"]"]);
        assert_eq!(names(Format::Yaml, yaml, "\"8"), ["on", "[\"8\"]"]);
        assert_eq!(names(Format::Yaml, yaml, "8\n"), ["on", "[8]"]);
    }

    #[test]
    fn json_properties_nest_through_lists() {
        let text =
            "{\n  // pinned\n  \"tasks\": [{ \"run\": \"cargo test\" }],\n  \"name\": \"demo\"\n}";
        assert_eq!(names(Format::Json, text, "cargo"), ["tasks", "run"]);
        assert_eq!(names(Format::Json, text, "\"demo\""), ["name"]);
    }

    #[test]
    fn yaml_keys_nest_through_mappings_and_sequences() {
        let text = "name: ci\njobs:\n  gate:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout\n";
        assert_eq!(
            names(Format::Yaml, text, "ubuntu"),
            ["jobs", "gate", "runs-on"]
        );
        assert_eq!(
            names(Format::Yaml, text, "actions/"),
            ["jobs", "gate", "steps", "uses"]
        );
        assert_eq!(names(Format::Yaml, text, "ci\n"), ["name"]);
        assert_eq!(names(Format::Yaml, text, "gate"), ["jobs", "gate"]);
    }

    #[test]
    fn yaml_spans_count_bytes_past_wide_characters() {
        let text = "title: \"ünïcödé\"\nmax: 3\n";
        let keys = keys_at(Format::Yaml, text, text.find('3').unwrap_or(0));
        assert_eq!(
            keys.iter()
                .map(|key| &text[key.span.clone()])
                .collect::<Vec<_>>(),
            ["max"]
        );
    }
}
