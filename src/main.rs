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

mod ask;
mod cli;
mod corelib;
mod data;
mod declaration;
mod defaults;
mod fetch;
mod files;
mod graph;
mod host;
mod init;
mod locate;
mod lsp;
mod merge;
mod nickel;
mod registry;
mod resolve;
mod sources;
mod state;
mod sync;
mod target;
mod text;
mod trace;
mod unit;
mod unread;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use crate::ask::Prompts;
use crate::cli::{Cli, Command, InitArgs, Settle, SyncArgs};
use crate::init::Declared;
use crate::sync::{Action, Existing, Verdict};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(project: &std::path::Path, command: Command) -> Result<ExitCode> {
    match command {
        Command::Trace {
            address,
            registries,
        } => {
            let root = fs::canonicalize(project)?;
            let registries = registries
                .into_iter()
                .map(|(name, dir)| Ok((name, fs::canonicalize(dir)?)))
                .collect::<std::io::Result<_>>()?;
            let drafts = registry::Drafts::new();
            let evaluated =
                registry::declaration(&root, &registries, &fetch::Pins::Offline, &drafts);
            let basis = match &evaluated {
                Ok(declaration) => trace::Basis::Evaluated(declaration),
                Err(error) => trace::Basis::Recorded(error.to_string()),
            };
            let trace = trace::trace(&root, &basis, address, None, &drafts)?;
            print!(
                "{}",
                trace::Terminal {
                    trace: &trace,
                    color: colored(),
                }
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Update { registries } => {
            let root = fs::canonicalize(project)?;
            let names: BTreeSet<String> = registries.into_iter().collect();
            let names = (!names.is_empty()).then_some(&names);
            for moved in graph::update(&root, &registry::registries(&root)?, names)? {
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
            let registries: BTreeMap<String, PathBuf> = registries
                .into_iter()
                .map(|(name, dir)| Ok((name, fs::canonicalize(dir)?)))
                .collect::<std::io::Result<_>>()?;
            let root = fs::canonicalize(project)?;
            if settle != Some(Settle::Keep) {
                let synced = sync::sync(&root, &registries, action, &existing(settle))?;
                return Ok(report(&synced));
            }
            let declaration = root.join(registry::DECLARATION);
            let held = fs::read_to_string(&declaration)?;
            match sync_keeping(&root, &declaration, &registries, &existing(settle), true) {
                Ok((synced, kept)) => {
                    for kept in &kept {
                        println!("{kept}");
                    }
                    Ok(report(&synced))
                }
                Err(error) => {
                    let before = (declaration.as_path(), Some(held));
                    Err(undo(&*error, before, None, Settle::command(settle))?.into())
                }
            }
        }
    }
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
pub(crate) fn root_of(start: &std::path::Path) -> Option<PathBuf> {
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

/// What a sync does with the values gens did not write: `--keep` adopts those that agree before
/// keeping the rest.
fn existing(settle: Option<Settle>) -> Existing {
    match settle {
        None => Existing::Leave,
        Some(Settle::Adopt | Settle::Keep) => Existing::Adopt,
        Some(Settle::Replace) => Existing::Replace,
        Some(Settle::Merge) => Existing::Merge,
    }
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

/// Syncs; with `keep`, writes the values gens did not write that `gens.ncl` can keep into it as
/// overrides and syncs again, recording them as gens's; the first sync, in conflict, wrote nothing.
fn sync_keeping(
    root: &std::path::Path,
    declaration: &std::path::Path,
    registries: &BTreeMap<String, PathBuf>,
    existing: &Existing,
    keep: bool,
) -> Result<(sync::Synced, Vec<init::Kept>)> {
    let synced = sync::sync(root, registries, Action::Apply, existing)?;
    if !keep {
        return Ok((synced, Vec::new()));
    }
    let (kept, overrides) = init::keep(root, &synced.changes)?;
    let Some(overrides) = overrides else {
        return Ok((synced, kept));
    };
    let current = fs::read_to_string(declaration)?;
    fs::write(
        declaration,
        format!("{}\n& {overrides}\n", current.trim_end()),
    )?;
    let taken = Existing::Kept(kept.iter().map(init::Kept::address).collect());
    let again = sync::sync(root, registries, Action::Apply, &taken)?;
    Ok((again, kept))
}

/// Fills the values `gens.ncl` leaves out, in one record after `base` with the ones `--set` gives.
fn capture(
    root: &std::path::Path,
    declaration: &std::path::Path,
    base: &str,
    mut sets: Vec<(String, init::Term)>,
    prompts: Option<&mut dyn Prompts>,
) -> Result<Vec<init::Captured>> {
    let captured = init::capture(root, prompts)?;
    if !captured.is_empty() {
        sets.extend(
            captured
                .iter()
                .map(|captured| (captured.path.clone(), captured.value.clone())),
        );
        fs::write(declaration, init::with_sets(base, &sets)?)?;
    }
    Ok(captured)
}

/// A file's text, or nothing when the project holds no such file.
fn held(file: &std::path::Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display()).into()),
    }
}

/// Puts a file back as `held` read it.
fn restore(file: &std::path::Path, held: Option<String>) -> std::io::Result<()> {
    match held {
        Some(text) => fs::write(file, text),
        None if file.exists() => fs::remove_file(file),
        None => Ok(()),
    }
}

/// A file and the text it held before gens changed it, none where there was no file.
type Before<'a> = (&'a std::path::Path, Option<String>);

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

fn init(project: &std::path::Path, arguments: InitArgs) -> Result<ExitCode> {
    let InitArgs {
        entries,
        git,
        path,
        dir,
        branch,
        tag,
        rev,
        settle,
        sets,
        refresh,
        yes,
    } = arguments;
    let declared = (git.is_some() || path.is_some()).then_some(Declared {
        git,
        path,
        branch,
        tag,
        rev,
        dir,
    });
    let root = fs::canonicalize(project)?;
    let declaration = root.join(registry::DECLARATION);
    let lock = root.join(fetch::LOCK);
    let held = [held(&declaration)?, held(&lock)?];
    let name = match &declared {
        Some(declared) => {
            let name = graph::name(&root, &declared.registry()?)?;
            init::identifier(&name)?;
            Some(name)
        }
        None => None,
    };
    let entries = entries
        .into_iter()
        .map(|entry| entry.within(name.as_deref()))
        .collect::<Result<Vec<_>>>()?;
    let registry = name.as_deref().zip(declared.as_ref());
    let source = match &held[0] {
        Some(held) if !refresh.is_empty() => Some(init::without(&declaration, held, &refresh)?),
        held => held.clone(),
    };
    let mut text = init::declaration(&declaration, source.as_deref(), registry, &entries)?;
    if text.is_none() && !refresh.is_empty() {
        text.clone_from(&source);
    }
    let base = text.clone().or_else(|| source.clone()).unwrap_or_default();
    let sets = sets
        .into_iter()
        .map(|(path, value)| init::set_value(path, value))
        .collect::<Result<Vec<_>>>()?;
    if !sets.is_empty() {
        text = Some(init::with_sets(&base, &sets)?);
    }
    if let Some(text) = &text {
        fs::write(&declaration, text)?;
    }
    let mut terminal = (!yes && asking()).then_some(ask::Terminal);
    let prompts = terminal
        .as_mut()
        .map(|terminal| terminal as &mut dyn Prompts);
    let synced = capture(&root, &declaration, &base, sets, prompts).and_then(|captured| {
        Ok((
            captured,
            sync_keeping(
                &root,
                &declaration,
                &BTreeMap::new(),
                &existing(settle),
                settle == Some(Settle::Keep),
            )?,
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
            Err(undo(&*error, before, lock, Settle::command(settle))?.into())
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
