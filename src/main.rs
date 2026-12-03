//! Prototype: a project's `gens.ncl` merges packages from registries and customizes them; each
//! package reads project files and declares values for them; meros writes those values into
//! the files the user also edits, and each owned value keeps the package part it came from.
//!
//! Usage: `gens sync PROJECT [--registry DIR]... [--check] [--adopt]`
//!        `gens explain PROJECT FILE#UNIT`

mod declaration;
mod explain;
mod nickel;
mod registry;
mod state;
mod sync;
mod target;
mod unit;

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::explain::Address;
use crate::sync::{Action, Existing, Verdict};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "usage: gens sync PROJECT [--registry DIR]... [--check] [--adopt]\n       gens explain PROJECT FILE#UNIT";

/// A command line, parsed.
enum Command {
    Sync {
        project: PathBuf,
        registries: Vec<PathBuf>,
        action: Action,
        existing: Existing,
    },
    Explain {
        project: PathBuf,
        address: Address,
    },
}

impl Command {
    fn parse(args: &[String]) -> Result<Self> {
        match args {
            [command, project, address] if command == "explain" => Ok(Self::Explain {
                project: project.into(),
                address: Address::parse(address)?,
            }),
            [command, project, rest @ ..] if command == "sync" => {
                let mut action = Action::Apply;
                let mut existing = Existing::Leave;
                let mut registries = Vec::new();
                let mut rest = rest.iter();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "--check" => action = Action::Check,
                        "--adopt" => existing = Existing::Adopt,
                        "--registry" => registries.push(rest.next().ok_or(USAGE)?.into()),
                        _ => return Err(USAGE.into()),
                    }
                }
                Ok(Self::Sync {
                    project: project.into(),
                    registries,
                    action,
                    existing,
                })
            }
            _ => Err(USAGE.into()),
        }
    }
}

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::Explain { project, address } => {
            println!(
                "{}",
                explain::explain(&fs::canonicalize(project)?, address)?
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Sync {
            project,
            registries,
            action,
            existing,
        } => {
            let registries = registries
                .iter()
                .map(fs::canonicalize)
                .collect::<std::io::Result<Vec<_>>>()?;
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    Command::parse(&args).and_then(run).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}
