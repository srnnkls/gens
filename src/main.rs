//! A project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package output it came from.

#![expect(
    clippy::disallowed_methods,
    reason = "binary: reads and writes project files, the environment and the clock"
)]
#![expect(
    clippy::disallowed_types,
    reason = "binary: runs git, prompts, and serves a language client"
)]
#![expect(clippy::print_stderr, reason = "binary: reports progress and errors")]
#![expect(clippy::print_stdout, reason = "binary: prints what a command reports")]

mod ask;
mod cache;
mod change;
mod cli;
mod corelib;
mod evaluation;
mod graph;
mod host;
mod init;
mod keep;
mod lsp;
mod paths;
mod resolve;
mod store;
mod sync;
mod trace;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use gens_editor::Drafts;
use gens_outputs::{Basis, Terminal};
use gens_project::DECLARATION;
use gens_registries::{Dir, Pins, RegistryName};

use crate::change::{Before, Change};
use crate::cli::{Cli, Command, ResolveArgs, Settling, SyncArgs, TraceArgs, UpdateArgs};
use crate::sync::{Action, Verdict};

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

fn run(project: &Path, command: Command) -> Result<ExitCode> {
    match command {
        Command::Trace(TraceArgs {
            address,
            registries,
        }) => {
            let root = fs::canonicalize(project)?;
            let registries = replaced(registries)?;
            let drafts = Drafts::new();
            let evaluated = evaluation::declaration(&root, &registries, Pins::Offline, &drafts);
            let basis = match evaluated {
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
        Command::Update(UpdateArgs { registries }) => {
            let root = fs::canonicalize(project)?;
            let names = registries.into_iter().map(RegistryName::from).collect();
            for moved in graph::update(&root, evaluation::registries(&root)?, names)? {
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
        Command::Resolve(ResolveArgs { file }) => {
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
            if settle != Settling::Keep {
                let synced = sync::sync(&root, &registries, action, &settle.first())?;
                return Ok(report(&synced));
            }
            let before = Change {
                declaration: Before {
                    text: Some(fs::read_to_string(root.join(DECLARATION))?),
                    root: &root,
                    name: DECLARATION,
                },
                lock: None,
            };
            match keep::sync(&root, &registries, settle) {
                Ok((synced, kept)) => {
                    for kept in &kept {
                        println!("{kept}");
                    }
                    Ok(report(&synced))
                }
                Err(error) => Err(before.failed(&error, settle.command())?.into()),
            }
        }
    }
}

/// The local directories `--registry` puts in place of registries `gens.ncl` declares.
fn replaced(registries: Vec<(String, PathBuf)>) -> Result<BTreeMap<RegistryName, Dir>> {
    registries
        .into_iter()
        .map(|(name, dir)| Ok((name.into(), paths::dir(&fs::canonicalize(dir)?)?)))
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
        Command::Init(_) | Command::Lsp | Command::Resolve(_) => Ok(here),
        Command::Sync(_) | Command::Update(_) | Command::Trace(_) => Err(format!(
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
