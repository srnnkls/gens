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
    /// Names the package part a written value comes from.
    Explain {
        /// The project root, holding `gens.ncl`.
        project: PathBuf,
        /// The value, as `FILE#UNIT`.
        address: Address,
    },
}

#[derive(Debug, Args)]
pub(crate) struct SyncArgs {
    /// The project root, holding `gens.ncl`.
    pub(crate) project: PathBuf,
    /// A directory of registries the declaration imports from.
    #[arg(long = "registry", value_name = "DIR")]
    pub(crate) registries: Vec<PathBuf>,
    /// Reports what would change without writing; fails if anything would.
    #[arg(long)]
    pub(crate) check: bool,
    /// Takes over values already present where a package declares them.
    #[arg(long)]
    pub(crate) adopt: bool,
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
