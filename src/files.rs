//! The project's files packages read, served to Nickel as packages of the core: `gens.files."go.mod"`,
//! a file's text by its path, `gens.glob."**/Cargo.toml"`, the texts of the files a pattern
//! matches by their paths, and `gens.paths."**/src/main.rs"`, those paths alone, outside nested
//! repositories other than submodules. gens reads only what a Nickel source names literally,
//! before evaluating; a file the project lacks is absent, so a package that never reads it never
//! fails on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use gens_registries::Inside;
use glob::{MatchOptions, Pattern};
use ignore::{DirEntry, Walk, WalkBuilder};
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::{Ast, Node, StringChunk};
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};
use serde::Serialize;

use crate::Result;
use crate::data;
use crate::nickel::Nickel;

/// The packages serving the fields of gens's core library that read the project.
pub(crate) const FILES: &str = "files";
pub(crate) const GLOB: &str = "glob";
pub(crate) const PATHS: &str = "paths";
/// Directories no pattern reaches: git's, and gens's own.
const UNWALKED: [&str; 2] = [".git", ".gens"];

/// What Nickel sources read of the project: files by path, files by pattern, and paths by pattern.
#[derive(Default)]
struct Reads {
    files: BTreeSet<String>,
    patterns: BTreeSet<String>,
    paths: BTreeSet<String>,
}

/// What gens serves: the packages' texts by name, and the project's files they hold.
pub(crate) struct Served {
    pub(crate) packages: Vec<(&'static str, String)>,
    /// The files read by path, present or not, and the files the text patterns matched.
    pub(crate) files: BTreeSet<String>,
}

/// The texts of `gens.files`, `gens.glob` and `gens.paths`, with what the Nickel files at
/// `sources` read.
pub(crate) fn serve(
    nickel: &mut Nickel,
    root: &Path,
    sources: &[impl AsRef<Path>],
) -> Result<Served> {
    let mut reads = Reads::default();
    for source in sources {
        nickel.parse(source.as_ref(), |ast| {
            scan(ast, &mut reads);
            Ok(())
        })?;
    }
    let mut files = BTreeMap::new();
    for name in &reads.files {
        if Inside::try_from(name.clone()).is_err() {
            return Err(
                format!("`files.\"{name}\"`: gens reads files inside the project only").into(),
            );
        }
        if let Some(text) = text(&root.join(name))? {
            files.insert(name.clone(), text);
        }
    }
    let (globbed, paths) = globbed(root, &reads.patterns, &reads.paths)?;
    let packages = vec![
        (FILES, data::print(&files)?),
        (GLOB, data::print(&globbed)?),
        (PATHS, data::print(&paths)?),
    ];
    let mut read = reads.files;
    read.extend(globbed.into_values().flat_map(BTreeMap::into_keys));
    Ok(Served {
        packages,
        files: read,
    })
}

/// A file's text; nothing for a file that is absent or not text.
fn text(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {
            Ok(None)
        }
        Err(error) => Err(format!("{}: {error}", path.display()).into()),
    }
}

/// Per text pattern, the texts of the project's files it matches, by path, and per path
/// pattern, the paths it matches, each to an empty record. One walk serves both and reads only
/// the files a text pattern matches; it honours the project's ignore files and stays out of
/// nested repositories other than declared submodules.
fn globbed(
    root: &Path,
    patterns: &BTreeSet<String>,
    paths: &BTreeSet<String>,
) -> Result<(Globbed<String>, Globbed<Empty>)> {
    let mut texts: Globbed<String> = BTreeMap::new();
    let mut listed: Globbed<Empty> = BTreeMap::new();
    for pattern in patterns {
        texts.entry(pattern.clone()).or_default();
    }
    for pattern in paths {
        listed.entry(pattern.clone()).or_default();
    }
    if patterns.is_empty() && paths.is_empty() {
        return Ok((texts, listed));
    }
    let compile = |patterns: &BTreeSet<String>, package: &str| {
        patterns
            .iter()
            .map(|pattern| compiled(pattern, package))
            .collect::<Result<Vec<_>>>()
    };
    let (text_patterns, path_patterns) = (compile(patterns, GLOB)?, compile(paths, PATHS)?);
    let options = MatchOptions {
        require_literal_separator: true,
        ..MatchOptions::new()
    };
    let matching = |compiled: &'_ [(String, Pattern)], relative: &Path| -> Vec<String> {
        compiled
            .iter()
            .filter(|(_, compiled)| compiled.matches_path_with(relative, options))
            .map(|(pattern, _)| pattern.clone())
            .collect()
    };
    for entry in walk(root) {
        let entry = entry?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let relative = entry.path().strip_prefix(root)?;
        let path = relative.to_string_lossy().into_owned();
        for pattern in matching(&path_patterns, relative) {
            listed
                .entry(pattern)
                .or_default()
                .insert(path.clone(), Empty {});
        }
        let matched = matching(&text_patterns, relative);
        if matched.is_empty() {
            continue;
        }
        let Some(text) = text(entry.path())? else {
            continue;
        };
        for pattern in matched {
            texts
                .entry(pattern)
                .or_default()
                .insert(path.clone(), text.clone());
        }
    }
    Ok((texts, listed))
}

fn walk(root: &Path) -> Walk {
    let top = root.to_owned();
    WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(move |entry| {
            !UNWALKED.iter().any(|name| entry.file_name() == *name) && !nested(&top, entry)
        })
        .build()
}

/// Whether a string in one of the project's Nickel files ends in `name`, as an import of a file
/// so named does.
pub(crate) fn nickel_names(root: &Path, name: &str) -> Result<bool> {
    let quoted = format!("{name}\"");
    for entry in walk(root) {
        let entry = entry?;
        let nickel = entry.file_type().is_some_and(|kind| kind.is_file())
            && entry.path().extension().is_some_and(|kind| kind == "ncl");
        if nickel && text(entry.path())?.is_some_and(|text| text.contains(&quoted)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `entry` is a repository below `root` other than a submodule.
fn nested(root: &Path, entry: &DirEntry) -> bool {
    entry.depth() > 0
        && entry.file_type().is_some_and(|kind| kind.is_dir())
        && entry.path().join(".git").exists()
        && !submodule(root, entry.path())
}

/// Whether `.gitmodules` of the repository holding `dir` declares it a submodule: the nearest
/// directory above it holding `.git`, or the project's root.
fn submodule(root: &Path, dir: &Path) -> bool {
    let Some(repository) = dir
        .ancestors()
        .skip(1)
        .find(|parent| *parent == root || parent.join(".git").exists())
    else {
        return false;
    };
    let (Ok(declared), Ok(relative)) = (
        fs::read_to_string(repository.join(".gitmodules")),
        dir.strip_prefix(repository),
    ) else {
        return false;
    };
    declared.lines().any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "path" && Path::new(value.trim().trim_matches('"')) == relative
        })
    })
}

/// Per pattern, what each path it matches holds.
type Globbed<T> = BTreeMap<String, BTreeMap<String, T>>;

/// What `gens.paths` holds per path: nothing beyond the path.
#[derive(Serialize)]
struct Empty {}

/// A literal pattern of `package`, refused when it reaches outside the project.
fn compiled(pattern: &str, package: &str) -> Result<(String, Pattern)> {
    if pattern.starts_with('/')
        || Path::new(pattern)
            .components()
            .any(|part| part.as_os_str() == "..")
    {
        return Err(
            format!("`{package}.\"{pattern}\"`: gens reads files inside the project only").into(),
        );
    }
    Pattern::new(pattern)
        .map(|compiled| (pattern.to_owned(), compiled))
        .map_err(|error| format!("`{package}.\"{pattern}\"`: {error}").into())
}

/// The paths and patterns read from `files`, `glob` and `paths`: by access, `files."go.mod"` or
/// `gens.glob."**/Cargo.toml"`, and by the literal names `std.record.has_field` and
/// `std.record.get_or` look up.
fn scan(ast: &Ast<'_>, into: &mut Reads) {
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
fn reader<'a>(ast: &Ast<'_>, reads: &'a mut Reads) -> Option<&'a mut BTreeSet<String>> {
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
        Some(&mut reads.patterns)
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
