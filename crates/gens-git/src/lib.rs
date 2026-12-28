//! Fetches git registries into the store every project shares, one read-only directory per
//! commit. Git goes through phora's mirrors, which a system phora shares. Reads the history of a
//! project's own files, and git's configuration for the project.

#![forbid(unsafe_code)]
#![deny(clippy::wildcard_enum_match_arm)]
#![expect(
    clippy::disallowed_methods,
    reason = "adapter: writes the store and finds phora's cache"
)]
#![expect(clippy::disallowed_types, reason = "adapter: runs git")]

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::string::FromUtf8Error;

use gens_registries::{
    Commit, Forges, GitUrl, NotACommit, Ref, RegistryKey, Resolution, Resolved, Revision, Source,
    VersionRange,
};
use phora::source::{
    GitBackend, ResolvePolicy, ResolveRequest, ResolvedRevision, RevisionSpec, SourceEntryKind,
    SourceError, SourceLocation, SourceStore as _, VersionRangeError,
};

/// The store of registry checkouts, filled from phora's git mirrors.
pub struct Store {
    dir: PathBuf,
    mirrors: PathBuf,
    git: GitBackend,
}

/// Why a registry is not in the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Its repository cannot be reached, or lacks the revision.
    #[error("registry {key}: {why}")]
    Unresolved {
        /// The registry.
        key: RegistryKey,
        /// What git says.
        why: SourceError,
    },
    /// None of its version tags is in the range it is declared at.
    #[error("registry {key}: {why}")]
    Unmatched {
        /// The registry.
        key: RegistryKey,
        /// Which versions there are.
        why: SourceError,
    },
    /// Its URL leads to a directory that is no repository.
    #[error("registry {key}: {url} is not a git repository")]
    NoRepository {
        /// The registry.
        key: RegistryKey,
        /// The URL.
        url: GitUrl,
    },
    /// Its revision is a range, and phora resolves it to a commit without a tag.
    #[error("registry {key}: phora names no tag for version {range}")]
    NoTag {
        /// The registry.
        key: RegistryKey,
        /// The range.
        range: VersionRange,
    },
    /// Its revision is a range phora does not read.
    #[error(transparent)]
    Range(#[from] VersionRangeError),
    /// Its commit cannot be read from the mirror.
    #[error(transparent)]
    Git(#[from] SourceError),
    /// phora takes no source by its name, or finds no cache directory.
    #[error(transparent)]
    Phora(#[from] phora::error::Error),
    /// Its commit cannot be written into the store.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// A symbolic link in it leads to a path that is no UTF-8.
    #[error(transparent)]
    Link(#[from] FromUtf8Error),
    /// Git names something else than a commit.
    #[error(transparent)]
    Commit(#[from] NotACommit),
}

impl Store {
    /// The store in a directory, which the first fetch creates.
    ///
    /// # Errors
    /// The user has no cache directory for phora's mirrors.
    pub fn new(dir: PathBuf) -> Result<Self, StoreError> {
        let mirrors = phora::paths::cache_root()?.join("git");
        Ok(Self {
            dir,
            git: GitBackend::new(mirrors.clone()),
            mirrors,
        })
    }

    /// What a registry's revision resolves to now.
    ///
    /// # Errors
    /// The repository cannot be reached, or lacks the revision.
    pub fn current(&self, key: &RegistryKey, source: &Source) -> Result<Resolved, StoreError> {
        let revision = match &source.revision {
            Revision::Ref(Ref::Default) => RevisionSpec::Default,
            Revision::Ref(Ref::Branch(branch)) => RevisionSpec::Branch(branch.clone()),
            Revision::Ref(Ref::Tag(tag)) => RevisionSpec::Tag(tag.clone()),
            Revision::Ref(Ref::Commit(commit)) => at(commit)?,
            Revision::Version(range) => RevisionSpec::Version(range.as_str().parse()?),
        };
        let request = request(key, &source.url, revision)?;
        fs::create_dir_all(&self.mirrors)?;
        let resolved = self
            .git
            .resolve(&request, ResolvePolicy::Refresh)
            .map_err(|why| {
                let key = key.clone();
                if matches!(why, SourceError::NoMatchingVersion { .. }) {
                    StoreError::Unmatched { key, why }
                } else {
                    StoreError::Unresolved { key, why }
                }
            })?;
        let (resolution, commit) = match (&source.revision, resolved.revision) {
            (
                Revision::Ref(named),
                ResolvedRevision::Commit(commit) | ResolvedRevision::Version { tag: _, commit },
            ) => (Resolution::Ref(named.clone()), commit),
            (Revision::Version(range), ResolvedRevision::Version { tag, commit }) => {
                let range = range.clone();
                (Resolution::Version { range, tag }, commit)
            }
            (Revision::Version(range), ResolvedRevision::Commit(_)) => {
                return Err(StoreError::NoTag {
                    key: key.clone(),
                    range: range.clone(),
                });
            }
            (Revision::Ref(_) | Revision::Version(_), ResolvedRevision::WorktreeHead(_)) => {
                return Err(StoreError::NoRepository {
                    key: key.clone(),
                    url: source.url.clone(),
                });
            }
        };
        Ok(Resolved {
            resolution,
            commit: commit.to_string().parse()?,
        })
    }

    /// The tag of a repository's newest version, prereleases aside; none where no tag is one.
    ///
    /// # Errors
    /// The repository cannot be reached.
    pub fn newest(&self, key: &RegistryKey, url: &GitUrl) -> Result<Option<String>, StoreError> {
        let request = request(key, url, RevisionSpec::Version("*".parse()?))?;
        fs::create_dir_all(&self.mirrors)?;
        match self.git.resolve(&request, ResolvePolicy::Refresh) {
            Ok(resolved) => match resolved.revision {
                ResolvedRevision::Version { tag, commit: _ } => Ok(Some(tag)),
                ResolvedRevision::Commit(_) | ResolvedRevision::WorktreeHead(_) => Ok(None),
            },
            Err(SourceError::NoMatchingVersion { .. }) => Ok(None),
            Err(why) => Err(StoreError::Unresolved {
                key: key.clone(),
                why,
            }),
        }
    }

    /// A commit's directory, if the store holds it.
    #[must_use]
    pub fn held(&self, commit: &Commit) -> Option<PathBuf> {
        Some(self.dir.join(commit.as_str())).filter(|dir| dir.is_dir())
    }

    /// A commit's directory, exported from the mirror unless the store holds it already. An
    /// export is written aside and moved into place whole, so a reader never sees a partial one.
    ///
    /// # Errors
    /// The commit cannot be fetched, or not be written into the store.
    pub fn check_out(
        &self,
        key: &RegistryKey,
        url: &GitUrl,
        commit: &Commit,
    ) -> Result<PathBuf, StoreError> {
        let dir = self.dir.join(commit.as_str());
        if dir.exists() {
            return Ok(dir);
        }
        let request = request(key, url, at(commit)?)?;
        fs::create_dir_all(&self.mirrors)?;
        let resolved = self
            .git
            .resolve(&request, ResolvePolicy::CachedOnly)
            .or_else(|_| self.git.resolve(&request, ResolvePolicy::Refresh))
            .map_err(|why| StoreError::Unresolved {
                key: key.clone(),
                why,
            })?;
        let partial = self.dir.join(format!(".{commit}.{}", std::process::id()));
        let entries = self.git.inventory(&resolved.snapshot, None)?.entries;
        let paths: Vec<_> = entries.iter().map(|entry| entry.path.clone()).collect();
        self.git.prefetch(&resolved.snapshot, &paths)?;
        for entry in entries {
            let path = partial.join(entry.path.as_str());
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let bytes = self.git.read(&resolved.snapshot, &entry.path)?.bytes;
            let mode = match entry.kind {
                SourceEntryKind::Symlink => {
                    symlink(String::from_utf8(bytes)?, &path)?;
                    continue;
                }
                SourceEntryKind::Executable => 0o555,
                SourceEntryKind::File => 0o444,
            };
            fs::write(&path, bytes)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
        }
        if let Err(error) = fs::rename(&partial, &dir) {
            fs::remove_dir_all(&partial)?;
            if !dir.exists() {
                return Err(error.into());
            }
        }
        Ok(dir)
    }
}

fn at(commit: &Commit) -> Result<RevisionSpec, phora::error::Error> {
    Ok(RevisionSpec::Commit(commit.as_str().parse()?))
}

/// What to ask git for. phora refuses a `/` in a source's name, which a registry's key may hold.
fn request(
    key: &RegistryKey,
    url: &GitUrl,
    revision: RevisionSpec,
) -> Result<ResolveRequest, phora::error::Error> {
    Ok(ResolveRequest {
        name: key.name().parse()?,
        location: SourceLocation::Git {
            url: url.to_string(),
        },
        revision,
    })
}

/// Why git's configuration cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum SettingError {
    /// Git does not run.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// It prints no UTF-8.
    #[error(transparent)]
    Utf8(#[from] FromUtf8Error),
}

/// What git's configuration for the project at `root` holds at a key, as git prints it; none
/// where it holds nothing.
///
/// # Errors
/// Git does not run, or prints no UTF-8.
pub fn setting(root: &Path, key: &str) -> Result<Option<String>, SettingError> {
    let output = Command::new("git")
        .args(["config", "--get", key])
        .current_dir(root)
        .output()?;
    let printed = String::from_utf8(output.stdout)?;
    Ok(output.status.success().then_some(printed))
}

/// Every version of a file below `root` in the history of the git repository there, newest
/// first; none where git has none.
pub fn versions<'r>(root: &'r Path, file: &Path) -> impl Iterator<Item = Vec<u8>> + use<'r> {
    let git = move |arguments: &[&OsStr]| {
        let output = Command::new("git")
            .arg("--literal-pathspecs")
            .args(arguments)
            .current_dir(root)
            .output()
            .ok()?;
        output.status.success().then_some(output.stdout)
    };
    let log = [
        "log",
        "--format=",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--",
    ]
    .map(OsStr::new);
    let log = git(&[&log[..], &[file.as_os_str()]].concat()).unwrap_or_default();
    let blobs: Vec<String> = String::from_utf8_lossy(&log)
        .lines()
        .filter_map(|line| line.split(' ').nth(3).map(str::to_owned))
        .collect();
    blobs
        .into_iter()
        .filter_map(move |blob| git(&["cat-file", "blob", &blob].map(OsStr::new)))
}

/// The forges whose short form a registry's `git` may take, as phora knows them.
#[must_use]
pub fn forges() -> Forges {
    let hosts = phora::config::builtin_forges().into_iter();
    let templates: BTreeMap<_, _> = hosts
        .filter_map(|(name, host)| Some((name, host.remote?.https_template()?.to_owned())))
        .collect();
    templates.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_git_holds_nothing_at_has_no_setting() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(setting(here, "gens.unset").unwrap(), None);
    }

    #[test]
    fn a_range_allows_the_tags_phora_allows() {
        let ranges = [
            "0.3",
            "^0.3",
            "~0.3.1",
            "=0.3",
            "=0.3.1",
            "0",
            "0.0.3",
            "1.2",
            "*",
            "0.*",
            ">0.2",
            ">=0.2, <0.4",
            ">=0.2 <0.4",
            "<=0.3",
            "0.3.0-rc.1",
            ">=0.3.0-rc.1, <0.4",
            " 0.3 ",
            "0.3.1+build",
            "",
            "v0.3",
            "0.3 || 0.4",
            "newest",
            "01.2",
        ];
        let tags = [
            "v0.3.0",
            "0.3.0",
            "v0.3.1",
            "v0.3.12",
            "v0.2.9",
            "v0.4.0",
            "v1.2.0",
            "v2.0.0",
            "v0.0.3",
            "v0.0.4",
            "v0.3.0-rc.1",
            "v0.3.0-rc.2",
            "v0.3.1-rc.1",
            "v0.4.0-rc.1",
            "v0.3.1+build.5",
            "v0",
            "v0.3",
            "vv0.3.0",
            "V0.3.0",
            " v0.3.0",
            "loqui-v0.3.0",
            "v0.3.0.1",
            "v00.3.0",
            "main",
            "",
        ];
        for range in ranges {
            let ours = range.parse::<VersionRange>().ok();
            let phoras = range.parse::<phora::source::VersionRange>().ok();
            assert_eq!(ours.is_some(), phoras.is_some(), "`{range}`");
            for tag in tags {
                assert_eq!(
                    ours.as_ref().map(|range| range.allows(tag)),
                    phoras.as_ref().map(|range| range.allows(tag)),
                    "`{range}` and {tag}"
                );
            }
        }
    }

    #[test]
    fn a_short_form_is_written_out_as_phora_writes_it() {
        let forges = forges();
        for (name, host) in phora::config::builtin_forges() {
            let remote = host.remote.unwrap();
            for path in ["srnnkls/loqui", "~srnnkls/loqui", "group/sub/loqui"] {
                let url = GitUrl::expand(&format!("{name}:{path}"), &forges).unwrap();
                let expected = phora::config::fill_template(remote.https_template().unwrap(), path);
                assert_eq!(url.as_str(), expected);
            }
        }
    }
}
