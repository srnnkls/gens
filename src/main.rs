//! A project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package output it came from.

#![expect(
    clippy::disallowed_methods,
    reason = "binary: reads and writes project files, the environment and the clock"
)]
#![expect(
    clippy::disallowed_types,
    reason = "binary: walks directories, runs git, prompts, and serves a language client"
)]
#![expect(clippy::print_stderr, reason = "binary: reports progress and errors")]
#![expect(clippy::print_stdout, reason = "binary: prints what a command reports")]

mod answers;
mod ask;
mod cache;
mod cli;
mod corelib;
mod data;
mod defaults;
mod files;
mod graph;
mod host;
mod locate;
mod lock;
mod lsp;
mod nickel;
mod project;
mod registry;
mod resolve;
mod sources;
mod state;
mod sync;
mod trace;
mod unread;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use gens_outputs::{Address, Basis, Change, DataFormat, Extent, Settle, Terminal, UnitPath};
use gens_project::{
    Captured, Cleared, Draft, FieldPath, Filled, Held, ImportName, Kept, Named, Term,
};
use gens_registries::{Dir, Pins, RegistryName};

use crate::cli::{Cli, Command, InitArgs, SyncArgs};
use crate::sync::{Action, Verdict};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(project: &Path, command: Command) -> Result<ExitCode> {
    match command {
        Command::Trace {
            address,
            registries,
        } => {
            let root = fs::canonicalize(project)?;
            let registries = replaced(registries)?;
            let drafts = registry::Drafts::new();
            let evaluated = registry::declaration(&root, &registries, Pins::Offline, &drafts);
            let basis = match &evaluated {
                Ok(declaration) => Basis::Evaluated(declaration),
                Err(error) => Basis::Recorded(error.to_string()),
            };
            let trace = trace::trace(&root, &basis, &address, None, &drafts)?;
            print!(
                "{}",
                Terminal {
                    trace: &trace,
                    color: colored(),
                }
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Update { registries } => {
            let root = fs::canonicalize(project)?;
            let names = registries.into_iter().map(RegistryName::from).collect();
            for moved in graph::update(&root, registry::registries(&root)?, names)? {
                println!("{moved}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Init(arguments) => {
            resolve::register();
            init(project, arguments)
        }
        Command::Lsp => {
            resolve::register();
            lsp::serve()?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Resolve { file } => {
            println!("{}", serde_json::to_string(&resolve::answer(&file)?)?);
            Ok(ExitCode::SUCCESS)
        }
        Command::Sync(SyncArgs {
            registries,
            check,
            settle,
        }) => {
            let action = if check { Action::Check } else { Action::Apply };
            if !check {
                resolve::register();
            }
            let registries = replaced(registries)?;
            let root = fs::canonicalize(project)?;
            let Settle::Keep(_) = settle.0 else {
                let synced = sync::sync(&root, &registries, action, &settle.0)?;
                return Ok(report(&synced));
            };
            let declaration = root.join(registry::DECLARATION);
            let held = fs::read_to_string(&declaration)?;
            match sync_keeping(&root, &declaration, &registries, &settle.0) {
                Ok((synced, kept)) => {
                    for kept in &kept {
                        println!("{kept}");
                    }
                    Ok(report(&synced))
                }
                Err(error) => {
                    let before = (declaration.as_path(), Some(held));
                    Err(undo(&*error, before, None, settle.command())?.into())
                }
            }
        }
    }
}

/// The local directories `--registry` puts in place of registries `gens.ncl` declares.
fn replaced(registries: Vec<(String, PathBuf)>) -> Result<BTreeMap<RegistryName, Dir>> {
    registries
        .into_iter()
        .map(|(name, dir)| Ok((name.into(), graph::dir(&fs::canonicalize(dir)?)?)))
        .collect()
}

/// The project's root: as given, or the nearest directory holding `gens.ncl` from the current
/// directory up to the repository's root; `gens init` starts a project in the current directory.
fn project(given: Option<PathBuf>, command: &Command) -> Result<PathBuf> {
    if let Some(given) = given {
        return Ok(given);
    }
    let here = std::env::current_dir()?;
    if let Some(root) = root_of(&here) {
        return Ok(root);
    }
    match command {
        Command::Init(_) | Command::Lsp | Command::Resolve { .. } => Ok(here),
        _ => Err(format!(
            "no {} here or above, up to the repository's root; `gens init` writes one",
            registry::DECLARATION
        )
        .into()),
    }
}

/// The nearest directory holding `gens.ncl`, from `start` up to the repository's root.
pub(crate) fn root_of(start: &Path) -> Option<PathBuf> {
    for dir in start.ancestors() {
        if dir.join(registry::DECLARATION).is_file() {
            return Some(dir.to_owned());
        }
        if dir.join(".git").exists() {
            break;
        }
    }
    None
}

/// Whether standard output takes color: a terminal, not `TERM=dumb`, and no `NO_COLOR`.
fn colored() -> bool {
    std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
        && !dumb()
}

/// Whether someone can be asked: standard input and error are a terminal, not `TERM=dumb`.
fn asking() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal() && !dumb()
}

fn dumb() -> bool {
    std::env::var_os("TERM").is_some_and(|term| term == "dumb")
}

fn report(synced: &sync::Synced) -> ExitCode {
    for change in &synced.changes {
        println!("{change}");
    }
    match synced.verdict {
        Verdict::Aligned => ExitCode::SUCCESS,
        Verdict::Pending | Verdict::Conflicted | Verdict::Marked => ExitCode::FAILURE,
    }
}

/// Syncs; to keep the values gens did not write, writes those `gens.ncl` can keep into it as
/// overrides and syncs again, recording them as gens's; the first sync, in conflict, wrote nothing.
fn sync_keeping(
    root: &Path,
    declaration: &Path,
    registries: &BTreeMap<RegistryName, Dir>,
    settle: &Settle,
) -> Result<(sync::Synced, Vec<Kept>)> {
    let synced = sync::sync(root, registries, Action::Apply, settle)?;
    let Settle::Keep(_) = settle else {
        return Ok((synced, Vec::new()));
    };
    let (kept, overrides) = gens_project::keep(keepable(root, &synced.changes)?);
    if overrides.is_empty() {
        return Ok((synced, kept));
    }
    let current = fs::read_to_string(declaration)?;
    fs::write(declaration, gens_project::merged(&current, &overrides))?;
    let taken = Settle::Keep(kept.iter().map(|kept| kept.address().clone()).collect());
    let again = sync::sync(root, registries, Action::Apply, &taken)?;
    Ok((again, kept))
}

/// The values gens did not write that the project's files hold where `gens.ncl` can override
/// their packages.
fn keepable(root: &Path, changes: &[Change]) -> Result<Vec<Held>> {
    let mut held = Vec::new();
    for (address, lineage) in changes.iter().filter_map(Change::keepable) {
        if let Some(at) = project::field_path(lineage.origin.path())
            && let Some(value) = value_at(root, &address)?
        {
            held.push(Held { address, at, value });
        }
    }
    Ok(held)
}

/// The value a project's file holds at an address; none at an element of a list, which no
/// override names, and none for a value Nickel cannot write.
fn value_at(root: &Path, address: &Address) -> Result<Option<Term>> {
    let file = address.file.under(root);
    let site = match &address.extent {
        Extent::Whole => return Ok(Some(Term::Text(fs::read_to_string(file)?))),
        Extent::Unit(UnitPath::Element { .. }) => return Ok(None),
        Extent::Unit(UnitPath::Declared(site)) => site,
    };
    let bytes = fs::read(file)?;
    let held = gens_outputs::held_value(DataFormat::of(&address.file)?, &bytes, site)?;
    Ok(held.and_then(|value| value.try_into().ok()))
}

/// Fills the values `gens.ncl` leaves out, in one record with the ones `--set` gives: as the
/// person at the terminal answers, or from the host.
fn capture(
    root: &Path,
    declaration: &Path,
    mut draft: Draft,
    interactive: bool,
) -> Result<Vec<Captured>> {
    let unfilled = registry::unfilled(root)?;
    let captured = if interactive {
        unfilled.answered(ask::ask)?
    } else {
        let mut captured = Vec::new();
        for filled in unfilled.filled()? {
            match filled {
                Filled::Set(value) => captured.push(value),
                Filled::LeftOut(left) => eprintln!("warning: {left}"),
            }
        }
        captured
    };
    if !captured.is_empty() {
        draft.fill(&captured)?;
        if let Some(text) = draft.text() {
            fs::write(declaration, text)?;
        }
    }
    Ok(captured)
}

/// The value `--set` gives a path: `PATH:=TERM` a Nickel term, `PATH=VALUE` a string as
/// written, or the one the environment variable `@env:NAME` names.
fn set_value(path: &str, value: String) -> Result<(FieldPath, Term)> {
    if let Some(path) = path.strip_suffix(':') {
        let term = project::expression(path, value)?;
        return Ok((path.parse()?, term));
    }
    let value = match value.strip_prefix("@env:") {
        Some(name) => std::env::var(name)
            .map_err(|_| format!("--set {path}=@env:{name}: {name} is not set"))?,
        None => value,
    };
    Ok((path.parse()?, Term::Text(value)))
}

/// A file's text, or nothing when the project holds no such file.
fn held(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display()).into()),
    }
}

/// Puts a file back as `held` read it.
fn restore(file: &Path, held: Option<String>) -> std::io::Result<()> {
    match held {
        Some(text) => fs::write(file, text),
        None if file.exists() => fs::remove_file(file),
        None => Ok(()),
    }
}

/// A file and the text it held before gens changed it, none where there was no file.
type Before<'a> = (&'a Path, Option<String>);

/// Ends a failed change of `gens.ncl`: puts it and `lock` back, unless the sync recorded values
/// as gens's that only the changed `gens.ncl` sets. Says which, and what finishes the change.
fn undo(
    error: &(dyn Error + 'static),
    declaration: Before<'_>,
    lock: Option<Before<'_>>,
    finish: &str,
) -> Result<String> {
    let (file, text) = declaration;
    if !error.is::<sync::Recorded>() {
        restore(file, text)?;
        if let Some((file, text)) = lock {
            restore(file, text)?;
        }
    } else if held(file)? != text {
        return Ok(format!(
            "{error}\ngens.ncl keeps the change; `{finish}` finishes it"
        ));
    }
    Ok(format!("{error}\ngens.ncl is left as it was"))
}

fn init(project: &Path, arguments: InitArgs) -> Result<ExitCode> {
    let InitArgs {
        entries,
        registry,
        settle,
        sets,
        refresh,
        yes,
    } = arguments;
    let root = fs::canonicalize(project)?;
    let declaration = root.join(registry::DECLARATION);
    let lock = root.join(lock::LOCK);
    let held = [held(&declaration)?, held(&lock)?];
    let registry = registry.declared(&gens_git::forges())?;
    let named = match registry {
        Some(registry) => Some(Named {
            name: ImportName::try_from(graph::name(&root, &registry)?)?,
            registry,
        }),
        None => None,
    };
    let entries = entries
        .into_iter()
        .map(|entry| entry.within(named.as_ref().map(|named| named.name.name())))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut draft = match held[0].clone() {
        Some(text) => {
            let spans = project::refilled(&declaration, &text, &refresh)?;
            let cleared = Cleared::new(text, spans);
            let top = project::top_level(&declaration, cleared.text())?;
            Draft::of(cleared, &top, named.as_ref(), &entries)?
        }
        None => Draft::new(env!("CARGO_PKG_VERSION"), named.as_ref(), &entries)?,
    };
    let sets = sets
        .into_iter()
        .map(|(path, value)| set_value(&path, value))
        .collect::<Result<Vec<_>>>()?;
    for (path, value) in sets {
        draft.set(path, value)?;
    }
    let text = draft.text();
    if let Some(text) = &text {
        fs::write(&declaration, text)?;
    }
    let interactive = !yes && asking();
    let synced = capture(&root, &declaration, draft, interactive).and_then(|captured| {
        Ok((
            captured,
            sync_keeping(&root, &declaration, &BTreeMap::new(), &settle.0)?,
        ))
    });
    match synced {
        Ok((captured, (synced, kept))) => {
            let written = if held[0].is_some() {
                "replaced"
            } else {
                "created"
            };
            if text.is_some() || !kept.is_empty() || !captured.is_empty() {
                println!("{}: {written}", registry::DECLARATION);
            }
            for captured in &captured {
                println!("{captured}");
            }
            for kept in &kept {
                println!("{kept}");
            }
            Ok(report(&synced))
        }
        Err(error) => {
            let [declared, pinned] = held;
            let before = (declaration.as_path(), declared);
            let lock = Some((lock.as_path(), pinned));
            Err(undo(&*error, before, lock, settle.command())?.into())
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    project(cli.project, &cli.command)
        .and_then(|project| run(&project, cli.command))
        .unwrap_or_else(|error| {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        })
}
