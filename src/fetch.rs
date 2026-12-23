//! Fetches git registries into the store every project shares, one read-only directory per
//! commit. Git goes through phora's mirrors, which a system phora shares.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use gens_registries::{Commit, Forges, GitUrl, RegistryKey, Revision, Source};
use phora::source::{
    GitBackend, ResolvePolicy, ResolveRequest, ResolvedRevision, RevisionSpec, SourceEntryKind,
    SourceLocation, SourceName, SourceStore,
};

use crate::Result;
use crate::cache;

/// The shared store of registry checkouts, filled from phora's git mirrors.
pub(crate) struct Store {
    dir: PathBuf,
    mirrors: PathBuf,
    git: GitBackend,
}

impl Store {
    pub(crate) fn open() -> Result<Self> {
        let mirrors = phora::paths::cache_root()?.join("git");
        Ok(Self {
            dir: cache::store()?,
            git: GitBackend::new(mirrors.clone()),
            mirrors,
        })
    }

    /// The commit a registry's revision names now.
    pub(crate) fn current(&self, key: &RegistryKey, source: &Source) -> Result<Commit> {
        let revision = match &source.revision {
            Revision::Default => RevisionSpec::Default,
            Revision::Branch(branch) => RevisionSpec::Branch(branch.clone()),
            Revision::Tag(tag) => RevisionSpec::Tag(tag.clone()),
            Revision::Commit(commit) => RevisionSpec::Commit(commit.as_str().parse()?),
        };
        fs::create_dir_all(&self.mirrors)?;
        let resolved = self
            .git
            .resolve(
                &request(key, &source.url, revision)?,
                ResolvePolicy::Refresh,
            )
            .map_err(|error| format!("registry {key}: {error}"))?;
        match resolved.revision {
            ResolvedRevision::Commit(commit) => Ok(commit.to_string().parse()?),
            ResolvedRevision::WorktreeHead(_) => {
                Err(format!("registry {key}: {} is not a git repository", source.url).into())
            }
        }
    }

    /// A commit's directory, if the store holds it.
    pub(crate) fn held(&self, commit: &Commit) -> Option<PathBuf> {
        Some(self.dir.join(commit.as_str())).filter(|dir| dir.is_dir())
    }

    /// A commit's directory, exported from the mirror unless the store holds it already. An
    /// export is written aside and moved into place whole, so a reader never sees a partial one.
    pub(crate) fn check_out(
        &self,
        key: &RegistryKey,
        url: &GitUrl,
        commit: &Commit,
    ) -> Result<PathBuf> {
        let dir = self.dir.join(commit.as_str());
        if dir.exists() {
            return Ok(dir);
        }
        let request = request(key, url, RevisionSpec::Commit(commit.as_str().parse()?))?;
        fs::create_dir_all(&self.mirrors)?;
        let resolved = self
            .git
            .resolve(&request, ResolvePolicy::CachedOnly)
            .or_else(|_| self.git.resolve(&request, ResolvePolicy::Refresh))
            .map_err(|error| format!("registry {key}: {error}"))?;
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
                    std::os::unix::fs::symlink(String::from_utf8(bytes)?, &path)?;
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

/// What to ask git for. phora refuses a `/` in a source's name, which a registry's key may hold.
fn request(key: &RegistryKey, url: &GitUrl, revision: RevisionSpec) -> Result<ResolveRequest> {
    Ok(ResolveRequest {
        name: key.name().parse::<SourceName>()?,
        location: SourceLocation::Git {
            url: url.to_string(),
        },
        revision,
    })
}

/// The forges whose short form a registry's `git` may take, as phora knows them.
pub(crate) fn forges() -> Forges {
    phora::config::builtin_forges()
        .into_iter()
        .filter_map(|(name, host)| Some((name, host.remote?.https_template()?.to_owned())))
        .collect()
}
