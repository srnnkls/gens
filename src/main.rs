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
mod nickel;
mod registry;
mod sources;
mod state;
mod sync;
mod target;
mod text;
mod unit;

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Cli, Command, SyncArgs};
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
        Command::Sync(SyncArgs {
            project,
            registries,
            check,
            adopt,
        }) => {
            let action = if check { Action::Check } else { Action::Apply };
            let existing = if adopt {
                Existing::Adopt
            } else {
                Existing::Leave
            };
            let registries = registries
                .into_iter()
                .map(|(name, dir)| Ok((name, fs::canonicalize(dir)?)))
                .collect::<std::io::Result<_>>()?;
            let synced = sync::sync(&fs::canonicalize(project)?, &registries, action, existing)?;
            for change in &synced.changes {
                println!("{change}");
            }
            Ok(match synced.verdict {
                Verdict::Aligned => ExitCode::SUCCESS,
                Verdict::Pending | Verdict::Conflicted => ExitCode::FAILURE,
            })
        }
    }
}

fn main() -> ExitCode {
    run(Cli::parse().command).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}
