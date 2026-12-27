//! The text of an address: keys as TOML writes them, and what picks one table or element of a list.

use alloc::borrow::Cow;
use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use toml_parser::decoder::ScalarKind;
use toml_parser::lexer::TokenKind;
use toml_parser::{ParseError, Raw, Source};
use toml_writer::{ToTomlKey as _, ToTomlValue as _, TomlKeyBuilder, TomlStringBuilder};

use crate::json;
use crate::unit::Id;

/// One step of an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// A key of a table.
    Key(String),
    /// The table of a list whose field `by` holds `id`, as `[name="x"]`.
    Table { by: String, id: Id },
    /// The element of a list that canonical JSON writes so, as `[="x"]`.
    Element(String),
}

impl Step {
    /// Whether both lead to the same place, in the same table of a list or in another.
    pub(crate) fn leads_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Table { by: one, .. }, Self::Table { by: two, .. }) => one == two,
            (Self::Key(_) | Self::Table { .. } | Self::Element(_), _) => self == other,
        }
    }
}

/// The steps a text writes; an element only as `written` gives it, the rest in any form TOML has.
pub(crate) fn steps(text: &str) -> Option<Vec<Step>> {
    let element = element(text).filter(|steps| written(steps) == text);
    element.or_else(|| path(text))
}

fn element(text: &str) -> Option<Vec<Step>> {
    text.match_indices("[=").find_map(|(at, _)| {
        let (list, element) = text.split_at_checked(at)?;
        let literal = element.strip_prefix("[=")?.strip_suffix(']')?;
        let mut steps = json::is_canonical(literal).then(|| path(list))??;
        steps.push(Step::Element(literal.to_owned()));
        Some(steps)
    })
}

fn path(text: &str) -> Option<Vec<Step>> {
    let mut reader = Reader { rest: text };
    let mut steps = Vec::new();
    loop {
        steps.push(Step::Key(reader.key()?));
        if reader.eat('[') {
            steps.push(reader.table()?);
        }
        if reader.rest.is_empty() {
            return Some(steps);
        }
        if !reader.eat('.') {
            return None;
        }
    }
}

/// Reads an address from its text, from left to right.
struct Reader<'t> {
    rest: &'t str,
}

impl<'t> Reader<'t> {
    fn eat(&mut self, expected: char) -> bool {
        let rest = self.rest.strip_prefix(expected);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn key(&mut self) -> Option<String> {
        let mut key = Cow::Borrowed("");
        let mut wrong: Option<ParseError> = None;
        token(self.run(is_bare)?)?.decode_key(&mut key, &mut wrong);
        wrong.is_none().then(|| key.into_owned())
    }

    /// What follows the opening bracket of a table.
    fn table(&mut self) -> Option<Step> {
        let by = self.key()?;
        let id = self.eat('=').then(|| self.id())??;
        self.eat(']').then_some(Step::Table { by, id })
    }

    fn id(&mut self) -> Option<Id> {
        let run = self.run(|char| is_bare(char) || char == '+')?;
        let mut text = Cow::Borrowed("");
        let mut wrong: Option<ParseError> = None;
        let kind = token(run)?.decode_scalar(&mut text, &mut wrong);
        if wrong.is_some() {
            return None;
        }
        match kind {
            ScalarKind::String => Some(Id::Text(text.into_owned())),
            ScalarKind::Integer(radix) => i64::from_str_radix(&text, radix.value())
                .ok()
                .map(Id::Integer),
            ScalarKind::Boolean(boolean) => Some(Id::Boolean(boolean)),
            ScalarKind::Float | ScalarKind::DateTime => None,
        }
    }

    /// Takes one string with its quotes, or else the characters `bare` accepts.
    fn run(&mut self, bare: impl Fn(char) -> bool) -> Option<&'t str> {
        let rest = match self.rest.chars().next() {
            Some(quote @ ('"' | '\'')) => after_string(self.rest, quote)?,
            Some(_) | None => self.rest.trim_start_matches(bare),
        };
        let run = self.rest.strip_suffix(rest)?;
        self.rest = rest;
        Some(run)
    }
}

/// What follows the TOML string a text begins with, on one line or several.
fn after_string(text: &str, quote: char) -> Option<&str> {
    let single = text.strip_prefix(quote)?;
    let several = strip_two(single, quote);
    let mut rest = several.unwrap_or(single);
    loop {
        if let Some(after) = rest.strip_prefix(quote) {
            if several.is_none() {
                return Some(after);
            }
            if let Some(after) = strip_two(after, quote) {
                return Some(after.trim_start_matches(quote));
            }
        }
        let mut chars = rest.chars();
        if chars.next()? == '\\' && quote == '"' {
            chars.next()?;
        }
        rest = chars.as_str();
    }
}

fn strip_two(text: &str, quote: char) -> Option<&str> {
    text.strip_prefix(quote)?.strip_prefix(quote)
}

/// The one TOML token a text is.
fn token(text: &str) -> Option<Raw<'_>> {
    let source = Source::new(text);
    let mut tokens = source.lex();
    let (token, end) = (tokens.next()?, tokens.next()?);
    (end.kind() == TokenKind::Eof).then(|| source.get(token))?
}

fn is_bare(char: char) -> bool {
    char.is_ascii_alphanumeric() || matches!(char, '_' | '-')
}

/// A key as TOML writes it, bare where it can be.
pub(crate) fn key(name: &str) -> String {
    TomlKeyBuilder::new(name).as_default().to_toml_key()
}

/// What picks a table of a list, as `[name="x"]`.
pub(crate) fn selector(by: &str, id: &Id) -> String {
    let id = match id {
        Id::Text(text) => TomlStringBuilder::new(text).as_default().to_toml_value(),
        Id::Integer(_) | Id::Boolean(_) => id.to_string(),
    };
    format!("[{}={id}]", key(by))
}

/// Steps as an address writes them.
pub(crate) fn written(steps: &[Step]) -> String {
    let mut text = String::new();
    for step in steps {
        match step {
            Step::Key(name) => {
                if !text.is_empty() {
                    text.push('.');
                }
                text.push_str(&key(name));
            }
            Step::Table { by, id } => text.push_str(&selector(by, id)),
            Step::Element(literal) => {
                text.push_str("[=");
                text.push_str(literal);
                text.push(']');
            }
        }
    }
    text
}
