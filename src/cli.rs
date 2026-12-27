//! The command line: what `gens` accepts, parsed into typed arguments.

#![deny(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Args, FromArgMatches, Parser, Subcommand};
use gens_outputs::{Address, Settle};
use gens_project::Requested;
use gens_registries::{Fields, Forges, NotARegistry, Registry};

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
    /// Moves registry pins in `gens.lock` to their revisions' current commits, and those of a
    /// `version` to the newest tag in its range.
    Update(UpdateArgs),
    /// Traces the values at an address to where they come from: who set each, the registries'
    /// default, and whether the file holds what gens wrote and what the next sync writes.
    Trace(TraceArgs),
    /// Serves the language server over stdin and stdout: a written value's trace on hover, where
    /// it is set on go to definition and its default on go to declaration, and gens's errors in
    /// `gens.ncl`.
    Lsp,
    /// Resolves the imports of `FILE`'s project to package roots, offline, and prints them as
    /// JSON with the files whose change makes them stale: the package driver the Nickel language
    /// server runs for `gens.ncl`.
    #[command(hide = true)]
    Resolve(ResolveArgs),
}

#[derive(Debug, Args)]
pub(crate) struct UpdateArgs {
    /// The registries to update; every git registry when none is named.
    pub(crate) registries: Vec<String>,
}

#[derive(Debug, Args)]
pub(crate) struct TraceArgs {
    /// A value, a table or a list, as `FILE#UNIT`, or a file, as `FILE`.
    pub(crate) address: Address,
    /// A local directory to use for a registry gens.ncl declares.
    #[arg(long = "registry", value_name = "NAME=DIR", value_parser = named::<PathBuf>)]
    pub(crate) registries: Vec<(String, PathBuf)>,
}

#[derive(Debug, Args)]
pub(crate) struct ResolveArgs {
    /// A file of the project.
    pub(crate) file: PathBuf,
}

#[derive(Debug, Args)]
pub(crate) struct SyncArgs {
    /// A local directory to use for a registry gens.ncl declares.
    #[arg(long = "registry", value_name = "NAME=DIR", value_parser = named::<PathBuf>)]
    pub(crate) registries: Vec<(String, PathBuf)>,
    /// Reports what would change without writing; fails if anything would.
    #[arg(long, conflicts_with = "keep")]
    pub(crate) check: bool,
    #[command(flatten)]
    pub(crate) settle: Settling,
}

#[derive(Debug, Args)]
pub(crate) struct InitArgs {
    /// The packages to merge, as `loqui.rust`, or `rust` from the registry --git or --path
    /// declares.
    #[arg(value_name = "PACKAGE")]
    pub(crate) entries: Vec<Requested>,
    #[command(flatten)]
    pub(crate) registry: RegistryFlags,
    #[command(flatten)]
    pub(crate) settle: Settling,
    /// Sets a package value in `gens.ncl`, as `go.module=example.com/demo`; the value is a string,
    /// or an environment variable's, as `go.module=@env:MODULE`. `PATH:=TERM` sets a Nickel term,
    /// as `license.terms:='Mit { holder = "Ines Bakker", year = "2024" }`.
    #[arg(long = "set", value_name = "PATH=VALUE", value_parser = named::<String>)]
    pub(crate) sets: Vec<(String, String)>,
    /// Fills a value marked `gens.Init` again from the host, replacing what `gens.ncl` holds, as
    /// `license.year`.
    #[arg(long, value_name = "PATH")]
    pub(crate) refresh: Vec<String>,
    /// Asks nothing in a terminal: fills the values marked `gens.Init` with their defaults.
    #[arg(short, long)]
    pub(crate) yes: bool,
}

/// The flags declaring a registry.
#[derive(Debug, Args)]
pub(crate) struct RegistryFlags {
    /// Declares a git registry, by URL or a forge's short form, as `github:srnnkls/loqui`; its
    /// manifest names it.
    #[arg(long, value_name = "URL", conflicts_with = "path")]
    git: Option<String>,
    /// Declares a registry in a directory, absolute or relative to the project; its manifest
    /// names it.
    #[arg(long, value_name = "DIR")]
    path: Option<String>,
    /// The directory inside the git repository holding the registry.
    #[arg(long, requires = "git")]
    dir: Option<String>,
    /// The branch to follow; the repository's default branch when no revision is given.
    #[arg(long, requires = "git", conflicts_with_all = ["tag", "rev", "version"])]
    branch: Option<String>,
    /// The tag to pin.
    #[arg(long, requires = "git", conflicts_with_all = ["rev", "version"])]
    tag: Option<String>,
    /// The commit to pin.
    #[arg(long, requires = "git", conflicts_with = "version")]
    rev: Option<String>,
    /// The versions to take the newest tag of, as Cargo reads them: `0.3` allows every `0.3.x`.
    #[arg(long, requires = "git", value_name = "RANGE")]
    version: Option<String>,
}

impl RegistryFlags {
    /// The registry the flags declare, if they do.
    pub(crate) fn declared(self, forges: &Forges) -> Result<Option<Registry>, NotARegistry> {
        let Self {
            git,
            path,
            dir,
            branch,
            tag,
            rev,
            version,
        } = self;
        if git.is_none() && path.is_none() {
            return Ok(None);
        }
        let fields = Fields {
            git,
            path,
            branch,
            tag,
            rev,
            version,
            dir,
        };
        Registry::declared(fields, forges).map(Some)
    }
}

/// The flag saying how a sync settles the values the files hold that gens did not write, or lack
/// though it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Settling {
    Leave,
    Keep,
    Replace,
    Adopt,
    Merge,
}

impl Settling {
    const GROUP: &str = "settle";

    const FLAGS: [(Self, &str, &str); 4] = [
        (
            Self::Keep,
            "keep",
            "Settles each conflict toward the file: writes the file's value into `gens.ncl` as an \
             override, and records it as gens's; records values that already agree too",
        ),
        (
            Self::Replace,
            "replace",
            "Settles each conflict toward the package: records the value as gens's and writes the \
             package's over the file's, or where the file lacks it; records values that already \
             agree too",
        ),
        (
            Self::Adopt,
            "adopt",
            "Records as gens's the values the files already hold where packages declare the same, \
             writing nothing; leaves conflicts as they are",
        ),
        (
            Self::Merge,
            "merge",
            "Keeps the edits of each file gens writes whole and merges what its package changes \
             into it, now and from then on; leaves conflicts over values as they are",
        ),
    ];
}

impl Settling {
    /// The `gens sync` settling values the same way.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::Leave => "gens sync",
            Self::Keep => "gens sync --keep",
            Self::Replace => "gens sync --replace",
            Self::Adopt => "gens sync --adopt",
            Self::Merge => "gens sync --merge",
        }
    }

    /// How the first sync settles them: `gens.ncl` keeps no value before it.
    pub(crate) fn first(self) -> Settle {
        match self {
            Self::Leave => Settle::Leave,
            Self::Keep | Self::Adopt => Settle::Adopt,
            Self::Replace => Settle::Replace,
            Self::Merge => Settle::Merge,
        }
    }
}

impl Args for Settling {
    fn augment_args(command: clap::Command) -> clap::Command {
        let flag = |(_, name, help)| {
            Arg::new(name)
                .long(name)
                .help(help)
                .action(ArgAction::SetTrue)
        };
        command
            .args(Self::FLAGS.map(flag))
            .group(ArgGroup::new(Self::GROUP).args(Self::FLAGS.map(|(_, name, _)| name)))
    }

    fn augment_args_for_update(command: clap::Command) -> clap::Command {
        Self::augment_args(command)
    }
}

impl FromArgMatches for Settling {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
        let given = Self::FLAGS
            .into_iter()
            .find_map(|(settle, name, _)| matches.get_flag(name).then_some(settle));
        Ok(given.unwrap_or(Self::Leave))
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), clap::Error> {
        *self = Self::from_arg_matches(matches)?;
        Ok(())
    }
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
    use clap::error::ErrorKind;
    use clap::{CommandFactory, Parser as _};

    use super::{Cli, Command, Settling};

    #[test]
    fn cli_is_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_registry_is_declared_at_one_revision() {
        let parsed = |flags: &[&str]| {
            let init = ["gens", "init", "--git", "github:srnnkls/loqui", "rust"];
            Cli::try_parse_from(init.iter().chain(flags)).map_err(|error| error.kind())
        };
        let flags = [
            ["--branch", "main"],
            ["--tag", "v0.3.0"],
            ["--rev", "33f75e5"],
            ["--version", "0.3"],
        ];
        for (at, flag) in flags.iter().enumerate() {
            assert!(parsed(flag).is_ok(), "{flag:?}");
            for other in &flags[at + 1..] {
                assert_eq!(
                    parsed(&[flag.as_slice(), other].concat()).err(),
                    Some(ErrorKind::ArgumentConflict),
                    "{flag:?} {other:?}"
                );
            }
        }
        let alone = Cli::try_parse_from(["gens", "--version"]);
        assert_eq!(
            alone.err().map(|error| error.kind()),
            Some(ErrorKind::DisplayVersion)
        );
    }

    #[test]
    fn a_sync_settles_one_way_at_most() {
        let settle = |flags: &[&str]| {
            let arguments = ["gens", "sync"].iter().chain(flags);
            match Cli::try_parse_from(arguments).ok()?.command {
                Command::Sync(sync) => Some(sync.settle),
                _ => None,
            }
        };
        assert_eq!(settle(&[]), Some(Settling::Leave));
        for (way, flag) in [
            (Settling::Keep, "--keep"),
            (Settling::Replace, "--replace"),
            (Settling::Adopt, "--adopt"),
            (Settling::Merge, "--merge"),
        ] {
            assert_eq!(settle(&[flag]), Some(way));
        }
        assert_eq!(settle(&["--keep", "--merge"]), None);
        assert_eq!(settle(&["--check", "--keep"]), None);
    }
}
