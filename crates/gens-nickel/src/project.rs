//! Reads a project's `gens.ncl` with Nickel, before anything it imports: what it declares and
//! merges at its top level, and where it sets a value.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use gens_outputs::PackageName;
use gens_project::{Entry, FieldPath, Term, TopLevel};
use gens_registries::{Forges, Oldest, Registry, RegistryName};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Import, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::position::TermPos;

use crate::error::{Error, Result};
use crate::nickel::{self, Nickel};
use crate::sources;

/// What the text of the `gens.ncl` at `path` declares, binds and merges.
///
/// # Errors
///
/// It is no Nickel, or declares a registry in no form gens reads.
pub fn top_level(path: &Path, text: &str, forges: &Forges) -> Result<TopLevel> {
    let read = Nickel::default().parse_text(path, text.to_owned(), |ast| {
        let mut imported = BTreeSet::new();
        imports(ast, &mut imported);
        Ok(TopLevel {
            declared: sources::project(ast, forges)?,
            imported,
            merged: merged_in(ast),
        })
    })?;
    read.map_err(Error::Manifest)
}

fn imports(ast: &Ast<'_>, into: &mut BTreeSet<RegistryName>) {
    if let Node::Let { bindings, body, .. } = &ast.node {
        for binding in *bindings {
            if let Node::Import(Import::Package { id }) = &binding.value.node
                && binding
                    .pattern
                    .try_as_any()
                    .is_some_and(|name| name.ident() == *id)
            {
                into.insert(id.label().into());
            }
        }
        imports(body, into);
    }
}

/// The registries the `gens.ncl` at `path` declares and the oldest gens it allows, read without
/// evaluating it, from its unsaved text where an editor holds it.
///
/// # Errors
///
/// It cannot be read, is no Nickel, or declares a registry in no form gens reads.
pub fn declared(
    path: &Path,
    unsaved: Option<&String>,
    forges: &Forges,
) -> Result<(BTreeMap<RegistryName, Registry>, Oldest)> {
    let read = Nickel::default().parse_held(path, unsaved, |ast| {
        let registries = sources::project(ast, forges)?;
        Ok((registries, sources::manifest(ast, forges)?.gens))
    });
    read.map_err(Error::of_declaration)?
        .map_err(Error::Manifest)
}

/// What a `gens.ncl` takes from the registries at its top level.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The entries it merges, as `& loqui.git`.
    pub merged: BTreeSet<Entry>,
    /// Where each package it takes as a field comes from, as `hk = loqui.git.hk`.
    pub parts: BTreeMap<PackageName, Part>,
}

/// A field of a registry's entry, as `loqui.git.hk`.
#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    /// The entry holding it.
    pub entry: Entry,
    /// Its name there.
    pub field: String,
}

/// What the `gens.ncl` at `path` takes, read from its unsaved text where an editor holds it.
///
/// # Errors
///
/// It cannot be read or is no Nickel.
pub fn taken(path: &Path, unsaved: Option<&String>) -> Result<Taken> {
    let read = |ast: &Ast<'_>| {
        let mut parts = BTreeMap::new();
        parts_in(ast, &mut parts);
        Taken {
            merged: merged_in(ast),
            parts,
        }
    };
    Nickel::default()
        .parse_held(path, unsaved, read)
        .map_err(Error::of_declaration)
}

fn parts_in(ast: &Ast<'_>, into: &mut BTreeMap<PackageName, Part>) {
    match &ast.node {
        Node::Let { body, .. } => parts_in(body, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| parts_in(arg, into)),
        Node::Record(record) => {
            for def in record.field_defs {
                if let [name] = def.path
                    && let Some(name) = name.try_as_ident()
                    && let Some(value) = &def.value
                    && let Some(part) = part_in(value)
                {
                    into.insert(name.label().into(), part);
                }
            }
        }
        _ => {}
    }
}

fn part_in(value: &Ast<'_>) -> Option<Part> {
    if let Node::PrimOpApp {
        op: PrimOp::Merge(_),
        args,
    } = &value.node
    {
        return args.iter().find_map(part_in);
    }
    let path = nickel::accessed(value)?;
    let names: Vec<&str> = path.names().collect();
    match names[..] {
        [registry, entry, field] => Some(Part {
            entry: Entry::of(registry.into(), entry),
            field: field.to_owned(),
        }),
        _ => None,
    }
}

/// The packages a file's top level merges by name.
fn merged_in(ast: &Ast<'_>) -> BTreeSet<Entry> {
    operands(ast).into_iter().map(|(entry, _)| entry).collect()
}

/// What a file's top level merges by name and where, through `let` bodies and both sides of `&`.
pub(crate) fn operands(ast: &Ast<'_>) -> Vec<(Entry, TermPos)> {
    match &ast.node {
        Node::Let { body, .. } => operands(body),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().flat_map(operands).collect(),
        _ => nickel::accessed(ast)
            .and_then(Entry::at)
            .map(|entry| (entry, ast.pos))
            .into_iter()
            .collect(),
    }
}

/// Where the text of the `gens.ncl` at `path` sets the values `gens init` is told to fill again.
///
/// # Errors
///
/// It is no Nickel, or sets no value at one of the paths.
pub fn refilled(path: &Path, text: &str, paths: &[String]) -> Result<Vec<Range<usize>>> {
    let mut nickel = Nickel::default();
    let mut spans = Vec::new();
    for refreshed in paths {
        let field: FieldPath = refreshed.parse()?;
        let names: Vec<&str> = field.names().collect();
        let found = nickel.parse_text(path, text.to_owned(), |ast| {
            let mut found = Vec::new();
            setting(ast, &names, &mut found);
            found
        })?;
        if found.is_empty() {
            return Err(Error::NotSet(refreshed.clone()));
        }
        spans.extend(found);
    }
    Ok(spans)
}

/// The spans of the field definitions setting a path, through `let` bodies, `&` and records.
fn setting(ast: &Ast<'_>, path: &[&str], into: &mut Vec<Range<usize>>) {
    match &ast.node {
        Node::Let { body, .. } => setting(body, path, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| setting(arg, path, into)),
        Node::Record(record) => {
            for def in record.field_defs {
                let names: Option<Vec<&str>> = def
                    .path
                    .iter()
                    .map(|element| match element {
                        FieldPathElem::Ident(ident) => Some(ident.label()),
                        FieldPathElem::Expr(expr) => match &expr.node {
                            Node::String(name) => Some(*name),
                            _ => None,
                        },
                    })
                    .collect();
                let Some(inner) = names.and_then(|names| path.strip_prefix(&names[..])) else {
                    continue;
                };
                if inner.is_empty() {
                    if let TermPos::Original(span) | TermPos::Inherited(span) = def.pos {
                        into.push(span.start.to_usize()..span.end.to_usize());
                    }
                } else if let Some(value) = &def.value {
                    setting(value, inner, into);
                }
            }
        }
        _ => {}
    }
}

/// The path an expression reads, as `rust.lints`; none for any other expression.
#[must_use]
pub fn field_path(expression: &str) -> Option<FieldPath> {
    Nickel::default()
        .parse_text(
            Path::new("lineage"),
            expression.to_owned(),
            nickel::accessed,
        )
        .ok()?
}

/// The expression `--set` gives the value at a path, once Nickel can read it.
///
/// # Errors
///
/// It is no Nickel expression.
pub fn expression(path: &FieldPath, source: String) -> Result<Term> {
    Nickel::default()
        .parse_text(Path::new("--set"), source.clone(), |_| ())
        .map_err(|why| Error::Expression {
            path: path.dotted(),
            why: Box::new(why),
        })?;
    Ok(Term::Source(source))
}

/// The completely evaluated value at a path.
pub(crate) fn evaluated(path: &FieldPath, value: &NickelValue) -> Result<Term> {
    if let Some(variant) = value.as_enum_variant() {
        let data = variant.arg.as_ref();
        let data = data.map(|data| evaluated(path, data)).transpose()?;
        return Ok(Term::Variant(
            variant.tag.label().to_owned(),
            data.map(Box::new),
        ));
    }
    if value.as_record().is_some() {
        return nickel::fields(value)
            .filter_map(|(name, field)| Some((name, field.value.as_ref()?)))
            .map(|(name, value)| Ok((name.to_owned(), evaluated(&path.child(name), value)?)))
            .collect::<Result<_>>()
            .map(Term::Record);
    }
    if let Some(array) = value.as_array() {
        return array
            .into_opt()
            .into_iter()
            .flat_map(|array| array.array.iter())
            .map(|element| evaluated(path, element))
            .collect::<Result<_>>()
            .map(Term::Array);
    }
    let number = value.as_number();
    if number.is_some_and(|number| !number.to_f64().is_finite()) {
        return Err(Error::TooLarge(path.clone()));
    }
    Ok(exported(serde_json::to_value(value)?))
}

fn exported(data: serde_json::Value) -> Term {
    match data {
        serde_json::Value::Null => Term::Null,
        serde_json::Value::Bool(boolean) => Term::Boolean(boolean),
        serde_json::Value::Number(number) => match number.as_i128() {
            Some(integer) => Term::Integer(integer),
            None => number
                .as_f64()
                .and_then(|float| float.try_into().ok())
                .map_or(Term::Null, Term::Float),
        },
        serde_json::Value::String(text) => Term::Text(text),
        serde_json::Value::Array(items) => Term::Array(items.into_iter().map(exported).collect()),
        serde_json::Value::Object(fields) => {
            let fields = fields.into_iter();
            Term::Record(
                fields
                    .map(|(name, value)| (name, exported(value)))
                    .collect(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use nickel_lang_core::identifier::Ident;
    use nickel_lang_core::parser::lexer::KEYWORDS;
    use nickel_lang_core::pretty::{enum_tag_quoted, ident_quoted};

    use super::*;

    #[test]
    fn names_are_quoted_as_nickel_quotes_them() {
        let names = [
            "a", "_a", "__a-b_1", "a'", "", "_", "-a", "1a", "a b", "a.b", "é", "a\"b", "a\\b",
            "%{a}", "%", "a\nb", "a\rb", "a\tb",
        ];
        for name in KEYWORDS.iter().copied().chain(names) {
            let ident = Ident::new(name);
            assert_eq!(gens_project::field_name(name), ident_quoted(ident));
            assert_eq!(gens_project::tag_name(name), enum_tag_quoted(ident));
        }
    }

    #[test]
    fn a_package_taken_out_of_an_entry_is_a_part_under_any_name() -> Result<()> {
        let text = "let loqui = import loqui in
            { registries.loqui.path = \"..\", hk = loqui.git.hk, own = loqui.git.hk }
            & loqui.common
            & {
                settings = { a = 1 } & loqui.git.settings & { b = 2 },
                ruff = loqui.python.ruff.lint,
                steps.ci = loqui.git.ci,
            }";
        let taken = taken(Path::new("/p/gens.ncl"), Some(&text.to_owned()))?;
        let entry = |name| Entry::of("loqui".into(), name);
        assert_eq!(taken.merged, [entry("common")].into());
        let part = |field: &str| Part {
            entry: entry("git"),
            field: field.to_owned(),
        };
        let parts = [("hk", "hk"), ("own", "hk"), ("settings", "settings")];
        assert_eq!(
            taken.parts,
            parts.map(|(name, field)| (name.into(), part(field))).into()
        );
        Ok(())
    }

    #[test]
    fn a_term_reads_back_as_the_value_it_was_written_from() -> Result<()> {
        let source = r#"{
            text = "a \"b\" %{"%"}{c} \\ \n\t",
            "own name" = [1, -2.5, 1e30, 18446744073709551615, true, null, []],
            tags = ['Mit { holder = "Ada" }, 'Port 80, 'None, 'default, '"two words" ('In {})],
        }"#;
        let mut nickel = Nickel::default();
        let mut read = |text: String| -> Result<Term> {
            let value = nickel.load_text(Path::new("term"), text)?;
            evaluated(&FieldPath::top("term"), &nickel.deep(value)?)
        };
        let term = read(source.to_owned())?;
        assert_eq!(read(term.to_string())?, term);
        let path = FieldPath::top("package").child("a value");
        let mut settings = gens_project::Settings::default();
        assert_eq!(settings.set(path, term.clone()), Ok(()));
        let around = |value| Term::Record([("a value".to_owned(), value)].into());
        assert_eq!(
            read(settings.to_string())?,
            Term::Record([("package".to_owned(), around(term))].into())
        );
        Ok(())
    }
}
