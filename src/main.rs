//! Prototype: a project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package output it came from.

mod cli;
mod data;
mod declaration;
mod defaults;
mod explain;
mod fetch;
mod files;
mod graph;
mod host;
mod init;
mod locate;
mod lsp;
mod nickel;
mod registry;
mod resolve;
mod sources;
mod state;
mod sync;
mod target;
mod text;
mod unit;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Cli, Command, InitArgs, SyncArgs};
use crate::init::Declared;
use crate::sync::{Action, Existing, Verdict};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(project: &std::path::Path, command: Command) -> Result<ExitCode> {
    match command {
        Command::Explain { address } => {
            println!(
                "{}",
                explain::explain(&fs::canonicalize(project)?, address)?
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
            adopt,
        }) => {
            let action = if check { Action::Check } else { Action::Apply };
            if !check {
                resolve::register();
            }
            let registries = registries
                .into_iter()
                .map(|(name, dir)| Ok((name, fs::canonicalize(dir)?)))
                .collect::<std::io::Result<_>>()?;
            let synced = sync::sync(
                &fs::canonicalize(project)?,
                &registries,
                action,
                existing(adopt),
            )?;
            Ok(report(&synced))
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

fn existing(adopt: bool) -> Existing {
    if adopt {
        Existing::Adopt
    } else {
        Existing::Leave
    }
}

fn report(synced: &sync::Synced) -> ExitCode {
    for change in &synced.changes {
        println!("{change}");
    }
    match synced.verdict {
        Verdict::Aligned => ExitCode::SUCCESS,
        Verdict::Pending | Verdict::Conflicted => ExitCode::FAILURE,
    }
}

/// Writes `gens.ncl` and syncs; a failed sync leaves `gens.ncl` and `gens.lock` as they were.
/// Syncs; with `keep`, writes the values the project set outside gens into `gens.ncl` and syncs
/// again, reporting both syncs' changes once.
fn sync_keeping(
    root: &std::path::Path,
    declaration: &std::path::Path,
    existing: Existing,
    keep: bool,
) -> Result<(sync::Synced, Vec<init::Kept>)> {
    let run = || sync::sync(root, &BTreeMap::new(), Action::Apply, existing);
    let synced = run()?;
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
    let mut again = run()?;
    let mut changes: Vec<_> = synced
        .changes
        .into_iter()
        .filter(|change| !change.left())
        .collect();
    changes.append(&mut again.changes);
    again.changes = changes;
    Ok((again, kept))
}

/// Fills the values marked `gens.Init` that `gens.ncl` leaves out, writing them with the values
/// `--set` gives into one record after `base`.
fn capture(
    root: &std::path::Path,
    declaration: &std::path::Path,
    base: &str,
    mut sets: Vec<(String, init::Term)>,
) -> Result<Vec<init::Captured>> {
    let captured = init::capture(root)?;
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

fn init(project: &std::path::Path, arguments: InitArgs) -> Result<ExitCode> {
    let InitArgs {
        entries,
        git,
        path,
        dir,
        branch,
        tag,
        rev,
        adopt,
        keep,
        sets,
        refresh,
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
    let synced = capture(&root, &declaration, &base, sets).and_then(|captured| {
        Ok((
            captured,
            sync_keeping(&root, &declaration, existing(adopt), keep)?,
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
            for (file, held) in [&declaration, &lock].into_iter().zip(held) {
                match held {
                    Some(text) => fs::write(file, text)?,
                    None if file.exists() => fs::remove_file(file)?,
                    None => {}
                }
            }
            Err(format!("{error}\ngens.ncl is left as it was").into())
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
