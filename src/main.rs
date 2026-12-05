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
mod nickel;
mod registry;
mod sources;
mod state;
mod sync;
mod target;
mod text;
mod unit;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Cli, Command, InitArgs, SyncArgs};
use crate::init::Declared;
use crate::sync::{Action, Existing, Verdict};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::Explain { project, address } => {
            println!(
                "{}",
                explain::explain(&fs::canonicalize(project)?, address)?
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Update {
            project,
            registries,
        } => {
            let root = fs::canonicalize(project)?;
            let names: BTreeSet<String> = registries.into_iter().collect();
            let names = (!names.is_empty()).then_some(&names);
            for moved in graph::update(&root, &registry::registries(&root)?, names)? {
                println!("{moved}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Init(arguments) => init(arguments),
        Command::Sync(SyncArgs {
            project,
            registries,
            check,
            adopt,
        }) => {
            let action = if check { Action::Check } else { Action::Apply };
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

/// Fills the values the merged packages mark for the host to fill, writing them into `gens.ncl`.
fn capture(root: &std::path::Path, declaration: &std::path::Path) -> Result<Vec<init::Captured>> {
    let captured = init::capture(root)?;
    if !captured.is_empty() {
        let sets: Vec<(String, serde_json::Value)> = captured
            .iter()
            .map(|captured| (captured.path.clone(), captured.value.clone()))
            .collect();
        let current = fs::read_to_string(declaration)?;
        fs::write(
            declaration,
            format!("{}\n& {}\n", current.trim_end(), init::assign(&sets)?),
        )?;
    }
    Ok(captured)
}

fn init(arguments: InitArgs) -> Result<ExitCode> {
    let InitArgs {
        project,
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
    let held = [&declaration, &lock].map(|file| match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display())),
    });
    let [declaration_text, lock_text] = held;
    let held = [declaration_text?, lock_text?];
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
    let mut text = init::declaration(&declaration, held[0].as_deref(), registry, &entries)?;
    if !sets.is_empty() {
        let base = text.as_deref().or(held[0].as_deref()).unwrap_or_default();
        let sets = sets
            .into_iter()
            .map(|(path, value)| {
                let value = init::set_value(&path, value)?;
                Ok((path, value))
            })
            .collect::<Result<Vec<_>>>()?;
        text = Some(format!("{}\n& {}\n", base.trim_end(), init::assign(&sets)?));
    }
    if let Some(text) = &text {
        fs::write(&declaration, text)?;
    }
    let synced = capture(&root, &declaration).and_then(|captured| {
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
    run(Cli::parse().command).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}
