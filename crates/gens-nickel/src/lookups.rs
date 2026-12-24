//! What packages look up in the project's files, as Nickel sources write it. gens finds only what
//! a source names literally, before evaluating; a file the project lacks is absent, so a package
//! that never reads it never fails on it.

use std::collections::BTreeSet;
use std::path::Path;

use gens_project::{FILES, GLOB, LookupNames, PATHS};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::{Ast, Node, StringChunk};
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};

use crate::error::Result;
use crate::nickel::Nickel;

/// The names the Nickel files at `sources` look up.
///
/// # Errors
///
/// A file cannot be read or is no Nickel.
pub fn lookup_names(nickel: &mut Nickel, sources: &[impl AsRef<Path>]) -> Result<LookupNames> {
    let mut named = LookupNames::default();
    for source in sources {
        nickel.parse(source.as_ref(), |ast| scan(ast, &mut named))?;
    }
    Ok(named)
}

/// The paths and patterns read from `files`, `glob` and `paths`: by access, `files."go.mod"` or
/// `gens.glob."**/Cargo.toml"`, and by the literal names `std.record.has_field` and
/// `std.record.get_or` look up.
fn scan(ast: &Ast<'_>, into: &mut LookupNames) {
    ast.traverse_ref(
        &mut |node: &Ast<'_>, (): &()| {
            match &node.node {
                Node::PrimOpApp {
                    op: PrimOp::RecordStatAccess(name),
                    args: [record],
                } => {
                    if let Some(read) = reader(record, into) {
                        read.insert(name.label().to_owned());
                    }
                }
                Node::App { head, args } if is_lookup(head) => {
                    let name = match args.first().map(|arg| &arg.node) {
                        Some(
                            Node::String(name) | Node::StringChunks([StringChunk::Literal(name)]),
                        ) => Some(*name),
                        _ => None,
                    };
                    if let (Some(name), Some(read)) =
                        (name, args.last().and_then(|record| reader(record, into)))
                    {
                        read.insert(name.to_owned());
                    }
                }
                _ => {}
            }
            TraverseControl::<(), ()>::Continue
        },
        &(),
    );
}

/// The reads a value called `files`, `glob` or `paths` collects into.
fn reader<'a>(ast: &Ast<'_>, reads: &'a mut LookupNames) -> Option<&'a mut BTreeSet<String>> {
    let name = match &ast.node {
        Node::Var(name)
        | Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(name),
            ..
        } => name.label(),
        _ => return None,
    };
    if name == FILES {
        Some(&mut reads.files)
    } else if name == GLOB {
        Some(&mut reads.texts)
    } else if name == PATHS {
        Some(&mut reads.paths)
    } else {
        None
    }
}

/// `std.record.has_field` or `std.record.get_or`.
fn is_lookup(ast: &Ast<'_>) -> bool {
    matches!(
        &ast.node,
        Node::PrimOpApp { op: PrimOp::RecordStatAccess(name), .. }
            if ["has_field", "get_or"].contains(&name.label())
    )
}
