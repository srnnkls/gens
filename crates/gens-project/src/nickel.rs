//! Names and strings as Nickel writes them.

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
/// The words that are no field name unless quoted.
const KEYWORDS: [&str; 25] = [
    "Dyn",
    "Number",
    "Bool",
    "String",
    "Array",
    "if",
    "then",
    "else",
    "forall",
    "in",
    "let",
    "rec",
    "match",
    "null",
    "true",
    "false",
    "fun",
    "import",
    "merge",
    "default",
    "doc",
    "optional",
    "priority",
    "force",
    "not_exported",
];

/// A field's name, quoted where it is no identifier.
#[must_use]
pub fn field_name(name: &str) -> String {
    if is_word(name) && !KEYWORDS.contains(&name) {
        name.to_owned()
    } else {
        quoted_name(name)
    }
}

/// An enum tag's name, quoted where it is no identifier; a keyword is one here.
#[must_use]
pub fn tag_name(name: &str) -> String {
    if is_word(name) {
        name.to_owned()
    } else {
        quoted_name(name)
    }
}

/// A string.
#[must_use]
pub fn string(text: &str) -> String {
    let mut written = String::from('"');
    for character in text.chars() {
        match character {
            '\\' => written.push_str("\\\\"),
            '"' => written.push_str("\\\""),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            '%' => written.push_str("\\%"),
            character => written.push(character),
        }
    }
    written.push('"');
    written
}

fn is_word(name: &str) -> bool {
    name.trim_start_matches('_')
        .starts_with(|first: char| first.is_ascii_alphabetic())
        && name
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '-'))
}

fn quoted_name(name: &str) -> String {
    let escaped = name
        .replace('\\', "\\\\")
        .replace("%{", "\\%{")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}
