//! Prototype: a project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package output it came from.

mod cli;
mod data;
mod declaration;
mod defaults;
mod explain;
mod facts;
mod fetch;
mod graph;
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
    let Some(text) = init::declaration(&declaration, held[0].as_deref(), registry, &entries)?
    else {
        return Ok(report(&sync::sync(
            &root,
            &BTreeMap::new(),
            Action::Apply,
            existing(adopt),
        )?));
    };
    fs::write(&declaration, &text)?;
    match sync::sync(&root, &BTreeMap::new(), Action::Apply, existing(adopt)) {
        Ok(synced) => {
            let written = if held[0].is_some() {
                "replaced"
            } else {
                "created"
            };
            println!("{}: {written}", registry::DECLARATION);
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
