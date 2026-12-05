//! A registry's packages declare every value `| default`, so a project overrides any of them with a
//! plain field; `outputs` only routes those values into files. `gens.defaults` marks a record of data so by rebuilding its fields, which drops
//! their other annotations: an annotated field inside one is refused before it is lost.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use nickel_lang_core::ast::record::FieldPathElem;
use nickel_lang_core::ast::{Ast, Import, Node, primop::PrimOp};
use nickel_lang_core::cache::InputFormat;
use nickel_lang_core::eval::value::NickelValue;
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::ident_quoted;
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};

use crate::Result;
use crate::graph::CORE;
use crate::nickel::{self, Nickel};
use crate::sources::{self, MANIFEST};

/// The fields of a package that hold no values of their own: the packages it requires, and the
/// files its values go into.
const ROUTING: [&str; 2] = ["requires", "outputs"];
/// The fields of gens's core library that read the project.
const PROJECT: [&str; 4] = ["facts", "files", "glob", "host"];

/// Fails naming the values a registry's package declares at any priority but `default`.
pub(crate) fn require(
    nickel: &mut Nickel,
    registry: &str,
    package: &str,
    value: NickelValue,
) -> Result<()> {
    let mut found = Vec::new();
    undefaulted(nickel, value, &mut vec![package.to_owned()], &mut found)?;
    let Some(first) = found.first() else {
        return Ok(());
    };
    let which = match found.len() - 1 {
        0 => format!("{first} is"),
        1 => format!("{first} and 1 more value are"),
        more => format!("{first} and {more} more values are"),
    };
    Err(format!(
        "registry {registry}: {which} not `| default`; a package declares every value a default, \
         data through `gens.defaults`, so a project overrides one with a plain field"
    )
    .into())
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
        let held = nickel.shallow(held).ok();
        if let Some(held) = held.filter(|held| held.as_record().is_some()) {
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

/// Fails naming a field in a registry's Nickel files that `gens.defaults` would strip of its
/// annotations.
pub(crate) fn keep_marks(nickel: &mut Nickel, registry: &str, dir: &Path) -> Result<()> {
    for file in sources(dir)? {
        let mut stripped = Vec::new();
        let mut imported = Vec::new();
        let mut project = None;
        nickel.parse(&file, |ast| {
            let mut core = Vec::new();
            core_names(ast, &mut core);
            let mut arguments = Vec::new();
            defaults_arguments(ast, &core, &mut arguments);
            for argument in arguments {
                annotated(argument, &mut Vec::new(), &mut stripped, &mut imported);
                project = project.or_else(|| reads_project(argument, &core));
            }
            Ok(())
        })?;
        if let Some(field) = project {
            let file = file.strip_prefix(dir).unwrap_or(&file).display();
            return Err(format!(
                "registry {registry}: {file}: `gens.defaults` would read `gens.{field}` even where \
                 a project overrides the value; declare it `| default` beside `gens.defaults`"
            )
            .into());
        }
        let base = file.parent().unwrap_or(dir);
        for path in imported {
            nickel.parse(&base.join(path), |ast| {
                annotated(ast, &mut Vec::new(), &mut stripped, &mut Vec::new());
                Ok(())
            })?;
        }
        if let Some(field) = stripped.first() {
            let file = file.strip_prefix(dir).unwrap_or(&file).display();
            return Err(format!(
                "registry {registry}: {file}: `gens.defaults` would drop the annotations on \
                 {field}; declare it `| default` beside `gens.defaults`"
            )
            .into());
        }
    }
    Ok(())
}

/// A registry's Nickel files: its manifest and those under each entry's directory, or every one
/// under the registry when its manifest names no entries.
pub(crate) fn sources(dir: &Path) -> Result<Vec<PathBuf>> {
    let manifest = dir.join(MANIFEST);
    let packages = if manifest.is_file() {
        Nickel::new([])
            .parse(&manifest, sources::manifest)?
            .packages
    } else {
        BTreeMap::new()
    };
    if packages.is_empty() {
        return nickel_files(dir);
    }
    let mut files = vec![manifest];
    for package in packages.values() {
        files.extend(nickel_files(&dir.join(package))?);
    }
    Ok(files)
}

/// The Nickel files under a directory.
fn nickel_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension() == Some(OsStr::new("ncl")) {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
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
