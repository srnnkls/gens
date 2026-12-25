//! JSON in the one form RFC 8785 gives a value.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use core::fmt::Write as _;

/// How deep the lists and objects of a value may lie in each other.
const DEPTH: u8 = 127;

/// A string.
#[must_use]
pub fn quoted(text: &str) -> String {
    let mut json = "\"".to_owned();
    for char in text.chars() {
        match char {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            '\u{8}' => json.push_str("\\b"),
            '\u{c}' => json.push_str("\\f"),
            '\0'..='\u{1f}' => {
                let _ = write!(json, "\\u{:04x}", u32::from(char));
            }
            char => json.push(char),
        }
    }
    json.push('"');
    json
}

/// Whether a text is one value in that form.
pub(crate) fn is_canonical(text: &str) -> bool {
    after_value(text, DEPTH) == Some("")
}

/// What follows the value a text begins with, none where it begins with no canonical one.
fn after_value(text: &str, depth: u8) -> Option<&str> {
    if let Some(items) = text.strip_prefix('[') {
        return after_items(items, ']', depth, after_value);
    }
    if let Some(members) = text.strip_prefix('{') {
        let mut last: Option<String> = None;
        return after_items(members, '}', depth, |member, depth| {
            let (name, rest) = string(member)?;
            let sorted = last
                .replace(name.clone())
                .is_none_or(|last| last.encode_utf16().lt(name.encode_utf16()));
            let value = rest.strip_prefix(':').filter(|_| sorted)?;
            after_value(value, depth)
        });
    }
    ["null", "true", "false"]
        .iter()
        .find_map(|word| text.strip_prefix(word))
        .or_else(|| Some(string(text)?.1))
        .or_else(|| after_number(text))
}

/// What follows a list or an object up to its `close`, given what follows an item.
fn after_items<'t>(
    items: &'t str,
    close: char,
    depth: u8,
    mut after_item: impl FnMut(&'t str, u8) -> Option<&'t str>,
) -> Option<&'t str> {
    let depth = depth.checked_sub(1)?;
    if let Some(rest) = items.strip_prefix(close) {
        return Some(rest);
    }
    let mut rest = after_item(items, depth)?;
    while let Some(item) = rest.strip_prefix(',') {
        rest = after_item(item, depth)?;
    }
    rest.strip_prefix(close)
}

/// The string a text begins with, and what follows it.
fn string(text: &str) -> Option<(String, &str)> {
    let mut chars = text.strip_prefix('"')?.chars();
    let mut held = String::new();
    loop {
        held.push(match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let (code, rest) = chars.as_str().split_at_checked(4)?;
                    chars = rest.chars();
                    char::from_u32(u32::from_str_radix(code, 16).ok()?)?
                }
                char => char,
            },
            char => char,
        });
    }
    let rest = text.strip_prefix(&quoted(&held))?;
    Some((held, rest))
}

/// What follows the number a text begins with.
fn after_number(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|char: char| {
        char.is_ascii_digit() || matches!(char, '-' | '+' | '.' | 'e')
    });
    let written = text.strip_suffix(rest)?;
    let number: f64 = written.parse().ok()?;
    let canonical = number.is_finite() && ryu_js::Buffer::new().format_finite(number) == written;
    canonical.then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_escapes_only_what_it_has_to() {
        let text = "a \"b\" \\ \n\r\t\u{8}\u{c}\u{1}\u{7f} é/😀";
        let json = "\"a \\\"b\\\" \\\\ \\n\\r\\t\\b\\f\\u0001\u{7f} é/😀\"";
        assert_eq!(quoted(text), json);
        assert!(is_canonical(json));
    }

    #[test]
    fn a_value_has_one_canonical_form() {
        for json in [
            "null",
            "true",
            r#"["a",1,[]]"#,
            r#"{"$float":"1.5"}"#,
            r#"{"a":{},"b":[{"c":null}]}"#,
            "{\"\u{10000}\":1,\"\u{e000}\":2}",
            "\"\u{7f}\"",
            "0",
            "-1.5",
            "100",
            "1.25",
            "0.000001",
            "1e-7",
            "-1.5e+300",
            "123456789012345680000",
            "1e+21",
            "1126880974464089.2",
        ] {
            assert!(is_canonical(json), "{json}");
        }
        for json in [
            "",
            "x",
            "nul",
            " 1",
            "1 ",
            "[1, 2]",
            "[1,]",
            "[1",
            r#"{"b":1,"a":2}"#,
            r#"{"a":1,"a":2}"#,
            "{\"\u{e000}\":1,\"\u{10000}\":2}",
            r#"{"a"}"#,
            r#""a"#,
            r#""\/""#,
            r#""\u0041""#,
            r#""\u000A""#,
            r#""\u001F""#,
            r#""\ud800""#,
            "\"\n\"",
            "01",
            "+1",
            "1.",
            "1.0",
            "-0",
            "1e5",
            "1E+21",
            "0.0000001",
            "1e400",
            "9007199254740993",
            "1126880974464089.3",
        ] {
            assert!(!is_canonical(json), "{json}");
        }
    }

    #[test]
    fn values_lie_only_so_deep_in_each_other() {
        let nested = |depth| "[".repeat(depth) + &"]".repeat(depth);
        assert!(is_canonical(&nested(127)));
        assert!(!is_canonical(&nested(128)));
    }
}
