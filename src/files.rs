//! What packages read of the project, served to Nickel as virtual files: `gens.files."go.mod"`,
//! a file's text by its path; `gens.glob."**/Cargo.toml"`, the texts of the files a pattern
//! matches by their paths; and the facts git and the clock give, `gens.facts.git.user` and
//! `gens.facts.date.year`. gens reads only what a Nickel source names literally, before
//! evaluating; a file the project lacks is absent, so a package that never reads it never fails
//! on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use glob::{MatchOptions, Pattern};
use ignore::WalkBuilder;
use nickel_lang_core::ast::primop::PrimOp;
use nickel_lang_core::ast::{Ast, Node, StringChunk};
use nickel_lang_core::traverse::{TraverseAlloc, TraverseControl};

use crate::Result;
use crate::data;
use crate::nickel::Nickel;
use crate::sources::inside;

/// The fields of gens's core library that read the project, and the virtual files serving them.
const FILES: (&str, &str) = ("files", "nickelfs://gens/files.ncl");
const GLOB: (&str, &str) = ("glob", "nickelfs://gens/glob.ncl");
/// The virtual file serving the facts git and the clock give, which `gens.facts` reads.
const HOST: &str = "nickelfs://gens/host.ncl";
/// The facts that change by machine and by day, under `gens.facts`.
const UNSTABLE: [&str; 2] = ["git", "date"];
/// Directories no pattern reaches: git's, and gens's own.
const UNWALKED: [&str; 2] = [".git", ".gens"];

/// What Nickel sources read of the project: files by path, files by pattern, and whether the
/// facts that change by machine and by day.
#[derive(Default)]
struct Reads {
    files: BTreeSet<String>,
    patterns: BTreeSet<String>,
    unstable: bool,
}

/// The facts git and the clock give: as they are, or changed, to find the values they reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    Real,
    Probe,
}

/// Serves `gens.files`, `gens.glob` and the facts git and the clock give with what the Nickel
/// files at `sources` read; whether they read the facts that change by machine and by day.
pub(crate) fn serve(
    nickel: &mut Nickel,
    root: &Path,
    sources: &[impl AsRef<Path>],
    host: Host,
) -> Result<bool> {
    let mut reads = Reads::default();
    for source in sources {
        nickel.parse(source.as_ref(), |ast| {
            scan(ast, &mut reads);
            Ok(())
        })?;
    }
    let mut files = BTreeMap::new();
    for name in reads.files {
        if !inside(Path::new(&name)) {
            return Err(
                format!("`files.\"{name}\"`: gens reads files inside the project only").into(),
            );
        }
        if let Some(text) = text(&root.join(&name))? {
            files.insert(name, text);
        }
    }
    nickel.virtual_file(FILES.1, data::print(&files)?);
    nickel.virtual_file(GLOB.1, data::print(&globbed(root, &reads.patterns)?)?);
    let facts = if reads.unstable {
        data::print(&host_facts(root, host)?)?
    } else {
        "{}".to_owned()
    };
    nickel.virtual_file(HOST, facts);
    Ok(reads.unstable)
}

/// The facts git and the clock give.
#[derive(Default, serde::Serialize)]
struct HostFacts {
    git: BTreeMap<&'static str, String>,
    date: BTreeMap<&'static str, String>,
}

/// git's `user.name` for the project and the current year, both changed when probing.
fn host_facts(root: &Path, host: Host) -> Result<HostFacts> {
    let output = Command::new("git")
        .args(["config", "user.name"])
        .current_dir(root)
        .output()?;
    let user = String::from_utf8(output.stdout)?.trim().to_owned();
    let year = year(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs());
    let (user, year) = match host {
        Host::Real => (user, year),
        Host::Probe => (format!("{user} (probe)"), year + 1),
    };
    let mut facts = HostFacts::default();
    if output.status.success() {
        facts.git.insert("user", user);
    }
    facts.date.insert("year", year.to_string());
    Ok(facts)
}

/// The UTC year of a time in seconds since the Unix epoch, by the proleptic Gregorian calendar.
fn year(seconds: u64) -> i64 {
    let days = i64::try_from(seconds / 86_400).unwrap_or(i64::MAX / 2) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    year_of_era + era * 400 + i64::from(month_from_march >= 10)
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

/// Per pattern, the texts of the project's files it matches, by path. The walk honours the
/// project's ignore files.
fn globbed(
    root: &Path,
    patterns: &BTreeSet<String>,
) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let mut found: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if patterns.is_empty() {
        return Ok(found);
    }
    let compiled = patterns
        .iter()
        .map(|pattern| {
            if pattern.starts_with('/')
                || Path::new(pattern)
                    .components()
                    .any(|part| part.as_os_str() == "..")
            {
                return Err(format!(
                    "`glob.\"{pattern}\"`: gens reads files inside the project only"
                ));
            }
            Pattern::new(pattern)
                .map(|compiled| (pattern.clone(), compiled))
                .map_err(|error| format!("`glob.\"{pattern}\"`: {error}"))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let options = MatchOptions {
        require_literal_separator: true,
        ..MatchOptions::new()
    };
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| !UNWALKED.iter().any(|name| entry.file_name() == *name))
        .build();
    for entry in walk {
        let entry = entry?;
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let relative = entry.path().strip_prefix(root)?;
        let matching: Vec<&String> = compiled
            .iter()
            .filter(|(_, compiled)| compiled.matches_path_with(relative, options))
            .map(|(pattern, _)| pattern)
            .collect();
        if matching.is_empty() {
            continue;
        }
        let Some(text) = text(entry.path())? else {
            continue;
        };
        let path = relative.to_string_lossy().into_owned();
        for pattern in matching {
            found
                .entry(pattern.clone())
                .or_default()
                .insert(path.clone(), text.clone());
        }
    }
    for pattern in patterns {
        found.entry(pattern.clone()).or_default();
    }
    Ok(found)
}

/// The paths and patterns read from `files` and `glob`: by access, `files."go.mod"` or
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
                    if UNSTABLE.contains(&name.label()) && named(record) == Some("facts") {
                        into.unstable = true;
                    }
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

/// The reads a value called `files` or `glob` collects into.
fn reader<'a>(ast: &Ast<'_>, reads: &'a mut Reads) -> Option<&'a mut BTreeSet<String>> {
    let name = named(ast)?;
    if name == FILES.0 {
        Some(&mut reads.files)
    } else if name == GLOB.0 {
        Some(&mut reads.patterns)
    } else {
        None
    }
}

/// The name a value is read by: a variable, `facts`, or a field, `gens.facts`.
fn named<'a>(ast: &'a Ast<'_>) -> Option<&'a str> {
    match &ast.node {
        Node::Var(name)
        | Node::PrimOpApp {
            op: PrimOp::RecordStatAccess(name),
            ..
        } => Some(name.label()),
        _ => None,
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

#[cfg(test)]
mod tests {
    use super::year;

    #[test]
    fn years_turn_at_midnight_utc_on_new_year() {
        assert_eq!(year(0), 1970);
        assert_eq!(year(1_735_689_599), 2024);
        assert_eq!(year(1_735_689_600), 2025);
        assert_eq!(year(1_709_164_800), 2024);
        assert_eq!(year(4_107_542_400), 2100);
    }
}
