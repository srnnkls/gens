//! The project's files packages read, `gens.files."go.mod"`: their text, served to Nickel as a
//! virtual file. gens reads only the files a Nickel source names literally, and a file the project
//! lacks is absent from the record, so a package that never reads it never fails on it.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::{Ast, Node};
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};

use crate::Result;
use crate::data;
use crate::nickel::Nickel;

/// The name Nickel sources import the files by.
pub(crate) const VIRTUAL: &str = "nickelfs://gens/files.ncl";
/// The field of gens's core library holding the files, and the name sources bind them to.
const FIELD: &str = "files";

/// The files the Nickel files at `sources` name, as a record of their texts.
pub(crate) fn record(
    nickel: &mut Nickel,
    root: &Path,
    sources: &[impl AsRef<Path>],
) -> Result<String> {
    let mut names = Vec::new();
    for source in sources {
        nickel.parse(source.as_ref(), |ast| {
            named(ast, &mut names);
            Ok(())
        })?;
    }
    let mut texts = BTreeMap::new();
    for name in names {
        if !crate::sources::inside(Path::new(&name)) {
            return Err(
                format!("`{FIELD}.\"{name}\"`: gens reads files inside the project only").into(),
            );
        }
        match fs::read_to_string(root.join(&name)) {
            Ok(text) => {
                texts.insert(name, text);
            }
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {}
            Err(error) => return Err(format!("{name}: {error}").into()),
        }
    }
    Ok(data::print(&texts)?)
}

/// The names accessed on a value called `files`, as in `files."go.mod"` or `gens.files."go.mod"`.
fn named(ast: &Ast<'_>, into: &mut Vec<String>) {
    ast.traverse_ref(
        &mut |node: &Ast<'_>, (): &()| {
            if let Node::PrimOpApp {
                op: PrimOp::RecordStatAccess(name),
                args: [record],
            } = &node.node
                && is_files(record)
            {
                into.push(name.label().to_owned());
            }
            TraverseControl::<(), ()>::Continue
        },
        &(),
    );
}

fn is_files(ast: &Ast<'_>) -> bool {
    match &ast.node {
        Node::Var(name)
        | Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(name),
            ..
        } => name.label() == FIELD,
        _ => false,
    }
}
