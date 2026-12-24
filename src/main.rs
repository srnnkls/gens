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
mod change;
mod cli;
mod corelib;
mod data;
mod defaults;
mod error;
mod evaluation;
mod generated;
mod graph;
mod host;
mod init;
mod keep;
mod locate;
mod lock;
mod lookups;
mod lsp;
mod nickel;
mod outputs;
mod project;
mod proposals;
mod registry;
mod report;
mod resolve;
mod sources;
mod state;
mod store;
mod sync;
mod trace;
mod units;
mod unread;
mod unset;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use gens_outputs::{Basis, Settle, Terminal};
use gens_project::DECLARATION;
use gens_registries::{Dir, Pins, RegistryName};

use crate::change::{Before, Change};
use crate::cli::{Cli, Command, SyncArgs};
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
            init::init(project, arguments)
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
            let before = Change {
                declaration: Before {
                    text: Some(fs::read_to_string(root.join(DECLARATION))?),
                    root: &root,
                    name: DECLARATION,
                },
                lock: None,
            };
            match keep::sync(&root, &registries, &settle.0) {
                Ok((synced, kept)) => {
                    for kept in &kept {
                        println!("{kept}");
                    }
                    Ok(report(&synced))
                }
                Err(error) => Err(before.failed(&*error, settle.command())?.into()),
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
            "no {DECLARATION} here or above, up to the repository's root; `gens init` writes one"
        )
        .into()),
    }
}

/// The nearest directory holding `gens.ncl`, from `start` up to the repository's root.
pub(crate) fn root_of(start: &Path) -> Option<PathBuf> {
    for dir in start.ancestors() {
        if dir.join(DECLARATION).is_file() {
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    project(cli.project, &cli.command)
        .and_then(|project| run(&project, cli.command))
        .unwrap_or_else(|error| {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        })
}
