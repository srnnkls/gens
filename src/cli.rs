//! The command line: what `gens` accepts, parsed into typed arguments.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::explain::Address;

/// Keeps a project's files aligned with the packages its `gens.ncl` declares.
#[derive(Debug, Parser)]
#[command(version, about, long_about = None)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Writes the declared values into the project's files.
    Sync(SyncArgs),
    /// Moves registry pins in `gens.lock` to their revisions' current commits.
    Update {
        /// The project root, holding `gens.ncl`.
        project: PathBuf,
        /// The registries to update; every git registry when none is named.
        registries: Vec<String>,
    },
    /// Names the package output a written value comes from.
    Explain {
        /// The project root, holding `gens.ncl`.
        project: PathBuf,
        /// The value, as `FILE#UNIT`, or a file written whole, as `FILE`.
        address: Address,
    },
}

#[derive(Debug, Args)]
pub(crate) struct SyncArgs {
    /// The project root, holding `gens.ncl`.
    pub(crate) project: PathBuf,
    /// A local directory to use for a registry gens.ncl declares.
    #[arg(long = "registry", value_name = "NAME=DIR", value_parser = registry_override)]
    pub(crate) registries: Vec<(String, PathBuf)>,
    /// Reports what would change without writing; fails if anything would.
    #[arg(long)]
    pub(crate) check: bool,
    /// Takes over values already present where a package declares them.
    #[arg(long)]
    pub(crate) adopt: bool,
}

fn registry_override(argument: &str) -> Result<(String, PathBuf), String> {
    match argument.split_once('=') {
        Some((name, dir)) if !name.is_empty() && !dir.is_empty() => {
            Ok((name.to_owned(), dir.into()))
        }
        _ => Err(format!("expected NAME=DIR, got `{argument}`")),
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Cli;

    #[test]
    fn cli_is_well_formed() {
        Cli::command().debug_assert();
    }
}
