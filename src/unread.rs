//! Refuses the settings of `gens.ncl` that nothing reads. Records stay open below a declared
//! field, so only top-level fields decide. The literal records merged at the top level have no
//! name: what reads a field only they set names it in `gens.ncl` or imports that file.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use gens_project::DECLARATION;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem, Record};
use nickel_lang_core::ast::{Ast, Node};
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::position::RawSpan;
use nickel_lang_core::pretty::ident_quoted;
use nickel_lang_core::traverse::{TraverseAlloc as _, TraverseControl};

use crate::error::Result;
use crate::nickel::{self, Nickel};
use crate::outputs::{LAYOUTS_FIELD, OUTPUTS, REQUIRES};
use crate::report::Report;
use crate::sources;

/// Stands in for `gens.ncl` without its literal records, beside it so its imports resolve.
const PACKAGES_ONLY: &str = "gens.packages.ncl";

struct Setting {
    path: Vec<String>,
    at: RawSpan,
}

#[derive(Default)]
struct Written {
    literals: Vec<RawSpan>,
    settings: Vec<Setting>,
    names_read: BTreeSet<String>,
}

/// The error naming each setting nothing reads, unless another file gens loaded reads `gens.ncl`.
/// `served` names the project's files whose text the packages read.
pub(crate) fn refusal(
    nickel: &mut Nickel,
    root: &Path,
    declaration: &NickelValue,
    served: &BTreeSet<String>,
) -> Result<Option<Report>> {
    let written = nickel.parse(&root.join(DECLARATION), |ast| {
        let mut written = Written::default();
        top_level(ast, &mut written);
        names_read(ast, &mut written.names_read);
        written
    })?;
    let Some(declared) = declared_by_packages(nickel, root, &written.literals) else {
        return Ok(None);
    };
    let Ok(project) = nickel.shallow(declaration.clone()) else {
        return Ok(None);
    };
    let required = required(nickel, &project);
    let unread: BTreeSet<String> = written
        .settings
        .iter()
        .map(|setting| &setting.path[0])
        .filter(|name| {
            !(is_gens_field(name)
                || declared.contains(*name)
                || written.names_read.contains(*name)
                || required.contains(*name)
                || is_package_or_hidden(nickel, &project, name))
        })
        .cloned()
        .collect();
    if unread.is_empty() || is_read(nickel, root, served) {
        return Ok(None);
    }
    let refused: Vec<(String, RawSpan)> = written
        .settings
        .iter()
        .filter(|setting| unread.contains(&setting.path[0]))
        .map(|setting| {
            let hint = intended(nickel, &project, &unread, &setting.path)
                .map_or_else(String::new, |path| {
                    format!("; did you mean {}?", dotted(&path))
                });
            let message = format!(
                "{}, set in {DECLARATION}:{}: no package declares {}{hint}",
                dotted(&setting.path),
                line(nickel, setting.at),
                dotted(&setting.path[..1]),
            );
            (message, setting.at)
        })
        .collect();
    let lines: Vec<&str> = refused.iter().map(|(line, _)| line.as_str()).collect();
    let text = format!(
        "{DECLARATION} sets values nothing reads:\n  {}",
        lines.join("\n  ")
    );
    Ok(Some(nickel.refusals(text, refused)))
}

fn is_gens_field(name: &str) -> bool {
    sources::FIELDS.contains(&name) || name == LAYOUTS_FIELD
}

fn top_level(ast: &Ast<'_>, into: &mut Written) {
    match &ast.node {
        Node::Let { body, .. } => top_level(body, into),
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => args.iter().for_each(|arg| top_level(arg, into)),
        Node::Record(record) => {
            if let Some(span) = ast.pos.into_opt() {
                into.literals.push(span);
                settings(record, &mut Vec::new(), None, &mut into.settings);
            }
        }
        _ => {}
    }
}

/// The values a literal record at `path` sets. One under a computed name counts as set at the
/// last literal name before it, written at `named_at`.
fn settings(
    record: &Record<'_>,
    path: &mut Vec<String>,
    named_at: Option<RawSpan>,
    into: &mut Vec<Setting>,
) {
    for def in record.field_defs {
        let Some(value) = &def.value else { continue };
        let depth = path.len();
        let literal = literal_names(def);
        let whole = literal.len() == def.path.len();
        let mut at = named_at;
        if let (Some((_, first)), Some((_, last))) = (literal.first(), literal.last()) {
            at = Some(RawSpan {
                end: last.end,
                ..*first
            });
        }
        path.extend(literal.into_iter().map(|(name, _)| name));
        if let Some(at) = at {
            match &value.node {
                Node::Record(inner) if whole && !inner.field_defs.is_empty() => {
                    settings(inner, path, Some(at), into);
                }
                _ if into.iter().any(|setting| setting.at == at) => {}
                _ => into.push(Setting {
                    path: path.clone(),
                    at,
                }),
            }
        }
        path.truncate(depth);
    }
}

/// The names of a field definition's path before the first computed one.
fn literal_names(def: &FieldDef<'_>) -> Vec<(String, RawSpan)> {
    def.path
        .iter()
        .map_while(|element| match element {
            FieldPathElem::Ident(name) => Some((name.label().to_owned(), name.pos.into_opt()?)),
            FieldPathElem::Expr(name) => match &name.node {
                Node::String(text) => Some(((*text).to_owned(), name.pos.into_opt()?)),
                _ => None,
            },
        })
        .collect()
}

fn names_read(ast: &Ast<'_>, into: &mut BTreeSet<String>) {
    ast.traverse_ref(
        &mut |node: &Ast<'_>, (): &()| {
            note_names(node, into);
            TraverseControl::<(), ()>::Continue
        },
        &(),
    );
}

/// Nickel's traversal skips a record's `include`s.
fn note_names(node: &Ast<'_>, into: &mut BTreeSet<String>) {
    match &node.node {
        Node::Var(name) => {
            into.insert(name.label().to_owned());
        }
        Node::Record(record) => {
            for include in record.includes {
                into.insert(include.ident.label().to_owned());
                include.metadata.annotation.traverse_ref(
                    &mut |node: &Ast<'_>, (): &()| {
                        note_names(node, into);
                        TraverseControl::<(), ()>::Continue
                    },
                    &(),
                );
            }
        }
        _ => {}
    }
}

/// The top-level fields of `gens.ncl` with its literal records emptied; nothing when that does
/// not evaluate.
fn declared_by_packages(
    nickel: &mut Nickel,
    root: &Path,
    literals: &[RawSpan],
) -> Option<BTreeSet<String>> {
    let mut text = nickel.text(literals.first()?.src_id).to_owned();
    let mut ranges: Vec<Range<usize>> = literals
        .iter()
        .map(|span| span.start.to_usize()..span.end.to_usize())
        .collect();
    ranges.sort_unstable_by_key(|range| Reverse(range.start));
    for range in ranges {
        let literal = text.get(range.clone())?;
        if !(literal.starts_with('{') && literal.ends_with('}')) {
            return None;
        }
        text.replace_range(range, "{}");
    }
    let path = root.join(PACKAGES_ONLY);
    nickel.source(&path, text);
    let packages = nickel.load(&path).ok()?;
    let packages = nickel.shallow(packages).ok()?;
    packages.as_record()?;
    Some(field_names(&packages).collect())
}

fn required(nickel: &mut Nickel, project: &NickelValue) -> BTreeSet<String> {
    let packages: Vec<String> = field_names(project).collect();
    packages
        .iter()
        .filter_map(|package| at(nickel, project, &[package, REQUIRES]))
        .flat_map(|requires| field_names(&requires).collect::<Vec<_>>())
        .collect()
}

/// Whether gens reads a top-level field as a package of the project's own, or the project marks
/// it `not_exported` to keep it. One that does not evaluate fails later, saying why.
fn is_package_or_hidden(nickel: &mut Nickel, project: &NickelValue, name: &str) -> bool {
    nickel::fields(project).any(|(key, field)| key == name && nickel::is_hidden(field))
        || at(nickel, project, &[name]).is_none_or(|value| {
            nickel::fields(&value).any(|(key, _)| [OUTPUTS, REQUIRES].contains(&key))
        })
}

/// Whether another file reads `gens.ncl`: a package its text, or a file gens loaded by import.
fn is_read(nickel: &Nickel, root: &Path, served: &BTreeSet<String>) -> bool {
    served
        .iter()
        .any(|file| Path::new(file).ends_with(DECLARATION))
        || nickel.imports(&root.join(DECLARATION))
}

/// The path a setting likely means: the same one under the only other top-level field that holds
/// it, or else that holds the record it would be set in.
fn intended(
    nickel: &mut Nickel,
    project: &NickelValue,
    unread: &BTreeSet<String>,
    path: &[String],
) -> Option<Vec<String>> {
    let (last, parents) = path[1..].split_last()?;
    let mut holding = Vec::new();
    let mut open = Vec::new();
    for name in field_names(project).filter(|name| !(unread.contains(name) || is_gens_field(name)))
    {
        let keys: Vec<&str> = std::iter::once(&name)
            .chain(parents)
            .map(String::as_str)
            .collect();
        let Some(record) = at(nickel, project, &keys).filter(|held| held.as_record().is_some())
        else {
            continue;
        };
        if field_names(&record).any(|key| key == *last) {
            holding.push(name);
        } else if !parents.is_empty() {
            open.push(name);
        }
    }
    let likely = if holding.is_empty() { open } else { holding };
    let [name] = likely.as_slice() else {
        return None;
    };
    Some(std::iter::once(name).chain(&path[1..]).cloned().collect())
}

fn field_names(record: &NickelValue) -> impl Iterator<Item = String> {
    nickel::fields(record).map(|(name, _)| name.to_owned())
}

/// The value at a path, evaluated to its outermost constructor; nothing where a field is missing
/// or does not evaluate.
fn at(nickel: &mut Nickel, record: &NickelValue, path: &[&str]) -> Option<NickelValue> {
    let mut value = record.clone();
    for key in path {
        let inner = nickel::field(&value, key)?;
        value = nickel.shallow(inner).ok()?;
    }
    Some(value)
}

fn line(nickel: &Nickel, at: RawSpan) -> usize {
    nickel.text(at.src_id)[..at.start.to_usize()]
        .matches('\n')
        .count()
        + 1
}

fn dotted(path: &[String]) -> String {
    path.iter()
        .map(|name| ident_quoted(Ident::new(name)))
        .collect::<Vec<_>>()
        .join(".")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    const PACKAGES: &str = r#"{
      cargo = { lints.clippy.todo | default = "deny", outputs = {} },
      go = { module | String, requires.golangci = {}, outputs = {} },
      golangci | optional,
    }"#;

    /// The lines refusing `gens.ncl`, reading `served`, beside `packages.ncl` and `more`.
    fn refused_serving(
        declaration: &str,
        more: &[(&str, &str)],
        served: &[&str],
    ) -> TestResult<Vec<String>> {
        let dir = tempfile::tempdir()?;
        let files = [(DECLARATION, declaration), ("packages.ncl", PACKAGES)];
        for (name, text) in files.iter().chain(more) {
            fs::write(dir.path().join(name), text)?;
        }
        let served = served.iter().map(|file| (*file).to_owned()).collect();
        let mut nickel = Nickel::default();
        let project = nickel.load(&dir.path().join(DECLARATION))?;
        let refusal = refusal(&mut nickel, dir.path(), &project, &served)?;
        let text = refusal.map_or_else(String::new, |error| error.to_string());
        Ok(text
            .lines()
            .skip(1)
            .map(|line| line.trim_start().to_owned())
            .collect())
    }

    fn refused(declaration: &str) -> TestResult<Vec<String>> {
        refused_serving(declaration, &[], &[])
    }

    #[test]
    fn a_field_no_package_declares_is_refused_with_the_likely_path() -> TestResult {
        assert_eq!(
            refused("(import \"packages.ncl\")\n& { rust.lints.clippy.todo = \"warn\" }")?,
            [
                "rust.lints.clippy.todo, set in gens.ncl:2: no package declares rust; \
                 did you mean cargo.lints.clippy.todo?"
            ]
        );
        assert_eq!(
            refused("(import \"packages.ncl\") & { golang = { module = \"m\" } }")?,
            [
                "golang.module, set in gens.ncl:1: no package declares golang; \
                 did you mean go.module?"
            ]
        );
        Ok(())
    }

    #[test]
    fn a_setting_nothing_reads_is_refused_where_it_is_named() -> TestResult {
        let dir = tempfile::tempdir()?;
        let main = dir.path().join(DECLARATION);
        fs::write(&main, "{ rust.lints.todo = \"warn\", go.x = 1 }")?;
        let mut nickel = Nickel::default();
        let project = nickel.load(&main)?;
        let refusal = refusal(&mut nickel, dir.path(), &project, &BTreeSet::default())?;
        let findings = refusal.ok_or("a setting nothing reads passed")?.findings;
        let labels = findings.iter().flat_map(|finding| &finding.labels);
        let named: Vec<&str> = labels
            .map(|label| &label.file.text[label.span.clone()])
            .collect();
        assert_eq!(named, ["rust.lints.todo", "go.x"]);
        Ok(())
    }

    #[test]
    fn a_computed_name_is_refused_at_the_name_before_it() -> TestResult {
        assert_eq!(
            refused(
                r#"let lint = "todo" in
                (import "packages.ncl") & { rust.lints."%{lint}" = 1, "%{lint}" = 2 }"#
            )?,
            ["rust.lints, set in gens.ncl:2: no package declares rust; \
                 did you mean cargo.lints?"]
        );
        Ok(())
    }

    #[test]
    fn a_field_something_reads_passes() -> TestResult {
        for declaration in [
            // Below a declared field every record is open.
            r#"(import "packages.ncl") & { cargo.lints.clippy.new = "warn", cargo.x.y = 1 }"#,
            r#"(import "packages.ncl") & { golangci.version = "2" }"#,
            r#"{ registries = {}, name = "app", gens = "0.1", packages = {}, layouts = {} }"#,
            r#"{ level = "warn", cargo.lints.clippy.todo = level } & (import "packages.ncl")"#,
            r#"(import "packages.ncl") & { shape = { x }, cargo | shape = {} }"#,
            r#"(import "packages.ncl") & { shape = Dyn, x = 1, cargo = { include x | shape } }"#,
            "{ own = { outputs = {} } }",
            "{ own = { requires.other = {}, outputs = {} }, other = {} }",
            "{ kept | not_exported = 1 }",
            r#"let mine = { tools = 1 } in
                (import "packages.ncl") & mine & { cargo.x = mine.tools }"#,
            "let all = fun held => held & { sum = held.a } in all { a = 1 }",
            "({ a = 1 } | { a | Number })",
            r#"(import "packages.ncl") & (if true then { a = 1 } else {})"#,
        ] {
            assert_eq!(refused(declaration)?, [""; 0], "{declaration}");
        }
        Ok(())
    }

    #[test]
    fn a_field_another_file_reads_passes() -> TestResult {
        let declaration = r#"{ versions.go = "1" } & (import "versions.ncl")"#;
        let importing = [(
            "versions.ncl",
            r#"{ cargo.x = (import "gens.ncl").versions.go }"#,
        )];
        assert_eq!(refused_serving(declaration, &importing, &[])?, [""; 0]);

        let declaration = "{ versions.go = \"1\" }";
        assert_eq!(refused_serving(declaration, &[], &["gens.ncl"])?, [""; 0]);
        assert_eq!(refused(declaration)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_path_two_packages_hold_is_not_suggested() -> TestResult {
        assert_eq!(
            refused("{ a.width = 1, a.outputs = {}, b.width = 1, b.outputs = {}, c.width = 1 }")?,
            ["c.width, set in gens.ncl:1: no package declares c"]
        );
        Ok(())
    }
}
