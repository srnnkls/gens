//! A registry's packages declare every value `| default`, so a project overrides any of them with a
//! plain field; `outputs` only routes those values into files, and a constant it writes itself is
//! refused. `gens.defaults` marks a record of data so by rebuilding its fields, which drops their
//! other annotations: an annotated field inside one is refused before it is lost.

use std::path::{Path, PathBuf};

use gens_registries::CORE;
use nickel_lang_core::ast::record::{FieldDef, FieldPathElem};
use nickel_lang_core::ast::typ::{Type, TypeF};
use nickel_lang_core::ast::{Ast, Import, MergePriority, Node, primop::PrimOp};
use nickel_lang_core::cache::InputFormat;
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::position::TermPos;
use nickel_lang_core::pretty::ident_quoted;
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};

use crate::error::{Error, Result};
use crate::nickel::{self, Nickel};

/// The fields of a package that hold no values of their own: the packages it requires, and the
/// files its values go into.
const ROUTING: [&str; 2] = ["requires", "outputs"];
/// The fields of gens's core library that read the project.
const PROJECT: [&str; 5] = ["facts", "files", "glob", "paths", "host"];

/// A package that declares a value a project cannot override.
#[derive(Debug, thiserror::Error)]
#[error("registry {registry}: {why}")]
pub struct BadPackage {
    registry: String,
    why: Undefaulted,
}

#[derive(Debug, thiserror::Error)]
enum Undefaulted {
    #[error(
        "{} not `| default`; a package declares every value a default, data through \
         `gens.defaults`, so a project overrides one with a plain field",
        counted(.first, *.more)
    )]
    Values { first: String, more: usize },
    #[error("{} as a package field `| default` and route it", constant(.first, *.more))]
    Constants { first: String, more: usize },
    #[error(
        "{file}: `gens.defaults` would read `gens.{field}` even where a project overrides the \
         value; declare it `| default` beside `gens.defaults`"
    )]
    ReadsProject { file: String, field: &'static str },
    #[error(
        "{file}: `gens.defaults` would drop the annotations on {field}; declare it `| default` \
         beside `gens.defaults`"
    )]
    Unmarked { file: String, field: String },
}

/// Fails naming the values a registry's package declares at any priority but `default`.
pub(crate) fn require(
    nickel: &mut Nickel,
    registry: &str,
    package: &str,
    value: NickelValue,
) -> Result<()> {
    let mut found = Vec::new();
    undefaulted(
        nickel,
        value.clone(),
        &mut vec![package.to_owned()],
        &mut found,
    )?;
    let refused = |why| BadPackage {
        registry: registry.to_owned(),
        why,
    };
    if let [first, more @ ..] = found.as_slice() {
        return Err(refused(Undefaulted::Values {
            first: first.clone(),
            more: more.len(),
        })
        .into());
    }
    let record = nickel.shallow(value)?;
    let mut keys = vec![package.to_owned(), "outputs".to_owned()];
    let found = nickel
        .parts(nickel::name_position(&record, "outputs"), |parts, _| {
            let mut found = Vec::new();
            for part in parts {
                match (part.below, &part.def.value) {
                    ([], Some(value)) => constants(value, &mut keys, &mut found),
                    (below, _) => constants_below(below, part.def, &mut keys, &mut found),
                }
            }
            found
        })?
        .unwrap_or_default();
    let [(first, at), more @ ..] = found.as_slice() else {
        return Ok(());
    };
    let refused = refused(Undefaulted::Constants {
        first: first.clone(),
        more: more.len(),
    });
    Err(match at.into_opt() {
        Some(span) => nickel.refusal(refused.to_string(), span).into(),
        None => refused.into(),
    })
}

fn counted(first: &str, more: usize) -> String {
    match more {
        0 => format!("{first} is"),
        1 => format!("{first} and 1 more value are"),
        more => format!("{first} and {more} more values are"),
    }
}

fn constant(first: &str, more: usize) -> String {
    let which = counted(first, more);
    match more {
        0 => format!("{which} a constant; declare it"),
        _ => format!("{which} constants; declare each"),
    }
}

/// The paths of the constants in `outputs`'s record literals, the values that read no variable but
/// `std`, with where each is written, leaving out those declared `| default` or `gens.Seed`.
fn constants(ast: &Ast<'_>, keys: &mut Vec<String>, into: &mut Vec<(String, TermPos)>) {
    match &ast.node {
        Node::Record(record) => {
            for def in record.field_defs {
                constants_below(def.path, def, keys, into);
            }
        }
        Node::PrimOpApp {
            op: PrimOp::Merge(_),
            args,
        } => {
            for arg in *args {
                constants(arg, keys, into);
            }
        }
        Node::Let { body, .. } => constants(body, keys, into),
        Node::Annotated { inner, .. } => constants(inner, keys, into),
        _ if !references(ast) => into.push((keys.join("."), ast.pos)),
        _ => {}
    }
}

/// The constants in what a field is defined as, under the names in `path`.
fn constants_below(
    path: &[FieldPathElem<'_>],
    def: &FieldDef<'_>,
    keys: &mut Vec<String>,
    into: &mut Vec<(String, TermPos)>,
) {
    let metadata = &def.metadata;
    let Some(value) = &def.value else { return };
    if metadata.priority == MergePriority::Bottom || seeded(metadata.annotation.contracts) {
        return;
    }
    let depth = keys.len();
    keys.extend(path.iter().map(|element| match element {
        FieldPathElem::Ident(ident) => ident_quoted(ident.ident()),
        FieldPathElem::Expr(_) => "<computed>".to_owned(),
    }));
    constants(value, keys, into);
    keys.truncate(depth);
}

/// Whether contracts include `gens.Seed`, however the contract is reached.
fn seeded(contracts: &[Type<'_>]) -> bool {
    contracts.iter().any(|contract| match &contract.typ {
        TypeF::Contract(ast) => match &ast.node {
            Node::Var(name) => name.label() == "Seed",
            Node::PrimOpApp {
                op: PrimOp::RecordStatAccess(field),
                ..
            } => field.label() == "Seed",
            _ => false,
        },
        _ => false,
    })
}

/// Whether a value reads a variable but `std`, as a package field or a function's parameter.
fn references(ast: &Ast<'_>) -> bool {
    ast.traverse_ref(
        &mut |node: &Ast<'_>, (): &()| match &node.node {
            Node::Var(name) if name.label() != "std" => TraverseControl::Return(()),
            _ => TraverseControl::Continue,
        },
        &(),
    )
    .is_some()
}

fn undefaulted(
    nickel: &mut Nickel,
    value: NickelValue,
    path: &mut Vec<String>,
    found: &mut Vec<String>,
) -> Result<()> {
    let record = nickel.shallow(value)?;
    let fields: Vec<_> = nickel::fields(&record)
        .filter(|(name, field)| {
            let routing = path.len() == 1 && ROUTING.contains(name);
            !(routing || nickel::is_hidden(field) || nickel::is_default(field))
        })
        .filter_map(|(name, field)| Some((name.to_owned(), field.value_with_pending_contracts()?)))
        .collect();
    for (name, held) in fields {
        path.push(name);
        let held = nickel.opened(held).ok();
        if let Some((_, held)) = held.filter(|(_, held)| held.as_record().is_some()) {
            undefaulted(nickel, held, path, found)?;
        } else {
            found.push(
                path.iter()
                    .map(|key| ident_quoted(Ident::new(key)))
                    .collect::<Vec<_>>()
                    .join("."),
            );
        }
        path.pop();
    }
    Ok(())
}

/// Fails naming a field in the Nickel `files` of a registry at `dir` that `gens.defaults` would
/// strip of its annotations.
///
/// # Errors
///
/// There is such a field, or a file is no Nickel.
pub fn keep_marks(
    nickel: &mut Nickel,
    registry: &str,
    dir: &Path,
    files: &[PathBuf],
) -> Result<()> {
    let refused = |why| {
        Error::from(BadPackage {
            registry: registry.to_owned(),
            why,
        })
    };
    for file in files {
        let mut stripped = Vec::new();
        let mut imported = Vec::new();
        let mut project = None;
        nickel.parse(file, |ast| {
            let mut core = Vec::new();
            core_names(ast, &mut core);
            let mut arguments = Vec::new();
            defaults_arguments(ast, &core, &mut arguments);
            for argument in arguments {
                annotated(argument, &mut Vec::new(), &mut stripped, &mut imported);
                project = project.or_else(|| reads_project(argument, &core));
            }
        })?;
        if let Some(field) = project {
            let file = file.strip_prefix(dir).unwrap_or(file).display().to_string();
            return Err(refused(Undefaulted::ReadsProject { file, field }));
        }
        let base = file.parent().unwrap_or(dir);
        for path in imported {
            nickel.parse(&base.join(path), |ast| {
                annotated(ast, &mut Vec::new(), &mut stripped, &mut Vec::new());
            })?;
        }
        if let Some(field) = stripped.into_iter().next() {
            let file = file.strip_prefix(dir).unwrap_or(file).display().to_string();
            return Err(refused(Undefaulted::Unmarked { file, field }));
        }
    }
    Ok(())
}

/// The names a file binds to gens's core library, `let gens = import gens in`.
fn core_names(ast: &Ast<'_>, into: &mut Vec<Ident>) {
    match &ast.node {
        Node::Let { bindings, body, .. } => {
            for binding in *bindings {
                if matches!(&binding.value.node, Node::Import(Import::Package { id }) if id.label() == CORE)
                    && let Some(name) = binding.pattern.try_as_any()
                {
                    into.push(name.ident());
                }
                core_names(&binding.value, into);
            }
            core_names(body, into);
        }
        Node::Annotated { inner, .. } => core_names(inner, into),
        _ => {}
    }
}

/// Every argument a file passes to `gens.defaults`.
fn defaults_arguments<'ast>(
    ast: &'ast Ast<'ast>,
    core: &[Ident],
    found: &mut Vec<&'ast Ast<'ast>>,
) {
    if let Node::App { head, args } = &ast.node
        && let Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(field),
            args: on,
        } = &head.node
        && field.label() == "defaults"
        && matches!(on.first().map(|on| &on.node), Some(Node::Var(name)) if core.contains(&name.ident()))
    {
        found.extend(args.iter());
    }
    let mut visit = |ast: &'ast Ast<'ast>| defaults_arguments(ast, core, found);
    match &ast.node {
        Node::App { head, args } => {
            visit(head);
            args.iter().for_each(visit);
        }
        Node::Let { bindings, body, .. } => {
            bindings.iter().for_each(|binding| visit(&binding.value));
            visit(body);
        }
        Node::Record(record) => record
            .field_defs
            .iter()
            .filter_map(|def| def.value.as_ref())
            .for_each(visit),
        Node::PrimOpApp { args, .. } => args.iter().for_each(visit),
        Node::Annotated { inner, .. } => visit(inner),
        Node::Fun { body, .. } => visit(body),
        Node::IfThenElse {
            cond,
            then_branch,
            else_branch,
        } => [cond, then_branch, else_branch]
            .into_iter()
            .for_each(|ast| visit(ast)),
        Node::Array(elements) => elements.iter().for_each(visit),
        _ => {}
    }
}

/// The field of gens's core library holding the project's files or facts that a value reads.
fn reads_project(ast: &Ast<'_>, core: &[Ident]) -> Option<&'static str> {
    ast.traverse_ref(
        &mut |node: &Ast<'_>, (): &()| match &node.node {
            Node::PrimOpApp {
                op: PrimOp::RecordStatAccess(field),
                args: [on],
            } if matches!(&on.node, Node::Var(name) if core.contains(&name.ident())) => PROJECT
                .into_iter()
                .find(|read| field.label() == *read)
                .into(),
            _ => TraverseControl::Continue,
        },
        &(),
    )
}

/// The paths of the annotated fields in a value's record literals, and the Nickel files it
/// imports, whose fields `gens.defaults` would rebuild too.
fn annotated(
    ast: &Ast<'_>,
    keys: &mut Vec<String>,
    into: &mut Vec<String>,
    imported: &mut Vec<PathBuf>,
) {
    match &ast.node {
        Node::Record(record) => {
            for def in record.field_defs {
                let depth = keys.len();
                keys.extend(def.path.iter().map(|element| match element {
                    FieldPathElem::Ident(ident) => ident_quoted(ident.ident()),
                    FieldPathElem::Expr(_) => "<computed>".to_owned(),
                }));
                let metadata = &def.metadata;
                if metadata.annotation.typ.is_some()
                    || !metadata.annotation.contracts.is_empty()
                    || metadata.opt
                    || metadata.not_exported
                {
                    into.push(keys.join("."));
                }
                if let Some(value) = &def.value {
                    annotated(value, keys, into, imported);
                }
                keys.truncate(depth);
            }
        }
        Node::Import(Import::Path { path, format }) if *format == InputFormat::Nickel => {
            imported.push(PathBuf::from(path));
        }
        Node::Annotated { inner, .. } => annotated(inner, keys, into, imported),
        Node::Let { body, .. } => annotated(body, keys, into, imported),
        Node::PrimOpApp { args, .. } => {
            for arg in *args {
                annotated(arg, keys, into, imported);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_constant_in_a_package_outputs_is_refused_at_the_literal()
    -> Result<(), Box<dyn std::error::Error>> {
        let text = "{ p = { outputs = { \"p.toml\" = { size = 42 } } } }";
        let mut nickel = Nickel::default();
        let record = nickel.load_text(Path::new("/reg/main.ncl"), text.to_owned())?;
        let record = nickel.shallow(record)?;
        let package = nickel::field(&record, "p").ok_or("no package p")?;
        let Err(Error::Reported(report)) = require(&mut nickel, "r", "p", package) else {
            return Err("a constant passed".into());
        };
        let finding = &report.findings[0];
        assert!(
            finding
                .message
                .contains("p.outputs.\"p.toml\".size is a constant")
        );
        let at = &finding.labels[0];
        assert_eq!(at.file.path.to_string(), "/reg/main.ncl");
        assert_eq!(&at.file.text[at.span.clone()], "42");
        Ok(())
    }
}
