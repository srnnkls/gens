//! The command line: what `gens` accepts, parsed into typed arguments.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::explain::Address;
use crate::init::Entry;

/// Keeps a project's files aligned with the packages its `gens.ncl` declares.
#[derive(Debug, Parser)]
#[command(version, about, long_about = None)]
pub(crate) struct Cli {
    /// The project root, holding `gens.ncl`; when not given, the nearest directory holding one,
    /// from the current directory up to the repository's root.
    #[arg(short = 'C', global = true, value_name = "DIR")]
    pub(crate) project: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Writes `gens.ncl` merging registry packages, or merges more into it, then syncs.
    Init(InitArgs),
    /// Writes the declared values into the project's files.
    Sync(SyncArgs),
    /// Moves registry pins in `gens.lock` to their revisions' current commits.
    Update {
        /// The registries to update; every git registry when none is named.
        registries: Vec<String>,
    },
    /// Names the package output a written value comes from.
    Explain {
        /// The value, as `FILE#UNIT`, or a file written whole, as `FILE`.
        address: Address,
    },
    /// Serves the language server over stdin and stdout: where a written value comes from on
    /// hover and where it is defined on go to definition, and gens's errors in `gens.ncl`.
    Lsp,
    /// Resolves the imports of `FILE`'s project to package roots, offline, and prints them as
    /// JSON with the files whose change makes them stale: the package driver the Nickel language
    /// server runs for `gens.ncl`.
    #[command(hide = true)]
    Resolve {
        /// A file of the project.
        file: PathBuf,
    },
}

#[derive(Debug, Args)]
pub(crate) struct SyncArgs {
    /// A local directory to use for a registry gens.ncl declares.
    #[arg(long = "registry", value_name = "NAME=DIR", value_parser = named::<PathBuf>)]
    pub(crate) registries: Vec<(String, PathBuf)>,
    /// Reports what would change without writing; fails if anything would.
    #[arg(long)]
    pub(crate) check: bool,
    /// Takes over values already present where a package declares them.
    #[arg(long)]
    pub(crate) adopt: bool,
}

#[derive(Debug, Args)]
pub(crate) struct InitArgs {
    /// The packages to merge, as `loqui.rust`, or `rust` from the registry --git or --path
    /// declares.
    #[arg(value_name = "PACKAGE")]
    pub(crate) entries: Vec<Entry>,
    /// Declares a git registry, by URL or a forge's short form, as `github:srnnkls/loqui`; its
    /// manifest names it.
    #[arg(long, value_name = "URL", conflicts_with = "path")]
    pub(crate) git: Option<String>,
    /// Declares a registry in a directory, absolute or relative to the project; its manifest
    /// names it.
    #[arg(long, value_name = "DIR")]
    pub(crate) path: Option<String>,
    /// The directory inside the git repository holding the registry.
    #[arg(long, requires = "git")]
    pub(crate) dir: Option<String>,
    /// The branch to follow; the repository's default branch when no revision is given.
    #[arg(long, requires = "git", conflicts_with_all = ["tag", "rev"])]
    pub(crate) branch: Option<String>,
    /// The tag to pin.
    #[arg(long, requires = "git", conflicts_with = "rev")]
    pub(crate) tag: Option<String>,
    /// The commit to pin.
    #[arg(long, requires = "git")]
    pub(crate) rev: Option<String>,
    /// Takes over values already present where a package declares them.
    #[arg(long, conflicts_with = "keep")]
    pub(crate) adopt: bool,
    /// Keeps values already present where a package declares others, as overrides in `gens.ncl`.
    #[arg(long)]
    pub(crate) keep: bool,
    /// Sets a package value in `gens.ncl`, as `go.module=example.com/demo`; the value is a string,
    /// or an environment variable's, as `go.module=@env:MODULE`. `PATH:=TERM` sets a Nickel term,
    /// as `license.terms:='Mit { holder = "Ines Bakker", year = "2024" }`.
    #[arg(long = "set", value_name = "PATH=VALUE", value_parser = named::<String>)]
    pub(crate) sets: Vec<(String, String)>,
    /// Fills a value marked `gens.Init` again from the host, replacing what `gens.ncl` holds, as
    /// `license.year`.
    #[arg(long, value_name = "PATH")]
    pub(crate) refresh: Vec<String>,
}

fn named<T: From<String>>(argument: &str) -> Result<(String, T), String> {
    match argument.split_once('=') {
        Some((name, value)) if !name.is_empty() && !value.is_empty() => {
            Ok((name.to_owned(), value.to_owned().into()))
        }
        _ => Err(format!("expected NAME=VALUE, got `{argument}`")),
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
