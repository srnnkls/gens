//! Fetches git registries, each pinned to a commit in `gens.lock`, into a store every project
//! shares: one read-only directory per commit under the user's cache. Git
//! goes through phora's mirrors, which a system phora shares.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use phora::source::{
    Commit, GitBackend, ResolvePolicy, ResolveRequest, ResolvedRevision, RevisionSpec,
    SourceEntryKind, SourceLocation, SourceName, SourceStore,
};
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::data;
use crate::sources::Revision;
use crate::unit::short;

pub(crate) const LOCK: &str = "gens.lock";
const HEADER: &str =
    "Written by gens: the commit each git registry is pinned to. `gens update` moves pins.";

/// Which pins a fetch may move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pins {
    /// Keeps every pin that still matches its declaration; pins the others.
    Keep,
    /// Keeps every pin; a registry without a matching pin is an error.
    Locked,
    /// Keeps every pin and reads only the store: a registry without a matching pin, or whose
    /// commit the store lacks, is an error. A language server reads this way.
    Offline,
    /// Moves the named registries' pins to their revisions' current commits, or every pin.
    Refresh(Option<BTreeSet<String>>),
}

impl Pins {
    /// Whether this fetch moves a registry's pin: a refresh names it, the registry importing it,
    /// or every registry.
    pub(crate) fn moves(&self, key: &str) -> bool {
        match self {
            Self::Refresh(names) => names.as_ref().is_none_or(|names| {
                names.iter().any(|name| {
                    key == name
                        || key
                            .strip_prefix(name.as_str())
                            .is_some_and(|rest| rest.starts_with('/'))
                })
            }),
            Self::Keep | Self::Locked | Self::Offline => false,
        }
    }
}

/// A git registry as fetched: its directory in the store and the commit it is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub(crate) dir: PathBuf,
    pub(crate) commit: String,
}

/// The pins, per registry.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Lock {
    registries: BTreeMap<String, Pin>,
}

/// A git registry as declared, and the commit it is pinned to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pin {
    git: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rev: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir: Option<String>,
    commit: String,
}

impl Pin {
    fn new(source: &Source<'_>, commit: String) -> Self {
        let (mut branch, mut tag, mut rev) = (None, None, None);
        match source.revision {
            Revision::Default => {}
            Revision::Branch(name) => branch = Some(name.clone()),
            Revision::Tag(name) => tag = Some(name.clone()),
            Revision::Commit(name) => rev = Some(name.clone()),
        }
        Self {
            git: source.url.to_owned(),
            branch,
            tag,
            rev,
            dir: source.dir.map(str::to_owned),
            commit,
        }
    }

    fn pins(&self, source: &Source<'_>) -> bool {
        *self == Self::new(source, self.commit.clone())
    }
}

/// A git registry as declared, and the repository it is fetched from when another than `url`.
pub(crate) struct Source<'a> {
    pub(crate) url: &'a str,
    pub(crate) revision: &'a Revision,
    pub(crate) dir: Option<&'a str>,
    pub(crate) mirror: Option<&'a str>,
}

impl Source<'_> {
    fn fetched_from(&self) -> &str {
        self.mirror.unwrap_or(self.url)
    }
}

/// Fetches git registries one by one, keeping or moving each one's pin, and writes the pins when
/// done. A registry is pinned under its key: the name `gens.ncl` gives it, or a path of names for
/// one a registry imports.
pub(crate) struct Fetcher {
    path: PathBuf,
    written: Option<Lock>,
    lock: Lock,
    pins: Pins,
    store: Option<Store>,
}

impl Fetcher {
    pub(crate) fn open(root: &Path, pins: Pins) -> Result<Self> {
        let path = root.join(LOCK);
        Ok(Self {
            written: data::read(&path)?,
            path,
            lock: Lock::default(),
            pins,
            store: None,
        })
    }

    /// A registry's checkout, at the commit its pin names or, when refreshing or unpinned, at
    /// the commit its revision names now.
    pub(crate) fn fetch(&mut self, key: &str, source: &Source<'_>) -> Result<Fetched> {
        let pinned = self.pinned(key).filter(|pin| pin.pins(source)).cloned();
        let refresh = self.pins.moves(key);
        let store = match &mut self.store {
            Some(store) => store,
            None => self.store.insert(Store::open()?),
        };
        let commit = match pinned {
            Some(pin) if !refresh => pin.commit,
            None if matches!(self.pins, Pins::Locked | Pins::Offline) => {
                return Err(
                    format!("registry {key} is not pinned in {LOCK}; a sync pins it").into(),
                );
            }
            _ => store.resolve(key, source.fetched_from(), source.revision)?,
        };
        if self.pins == Pins::Offline && !store.holds(&commit) {
            return Err(format!(
                "registry {key}: {} is not fetched yet; a sync fetches it",
                short(&commit)
            )
            .into());
        }
        let dir = store.checkout(key, source.fetched_from(), &commit)?;
        self.lock
            .registries
            .insert(key.to_owned(), Pin::new(source, commit.clone()));
        Ok(Fetched { dir, commit })
    }

    /// Keeps a registry's pin without fetching it, as when a local directory replaces it.
    pub(crate) fn keep(&mut self, key: &str) {
        if let Some(pin) = self.pinned(key).cloned() {
            self.lock.registries.insert(key.to_owned(), pin);
        }
    }

    /// The commit each registry was pinned to before this fetch.
    pub(crate) fn before(&self) -> BTreeMap<String, String> {
        self.written
            .iter()
            .flat_map(|lock| &lock.registries)
            .map(|(key, pin)| (key.clone(), pin.commit.clone()))
            .collect()
    }

    /// Writes the pins, unless locked; a project without git registries gets no lock.
    pub(crate) fn finish(self) -> Result<()> {
        if matches!(self.pins, Pins::Locked | Pins::Offline)
            || (self.written.is_none() && self.lock.registries.is_empty())
        {
            return Ok(());
        }
        data::write(&self.path, HEADER, &self.lock)
    }

    /// The tag a registry was pinned at before this fetch.
    pub(crate) fn tag(&self, key: &str) -> Option<&str> {
        self.pinned(key)?.tag.as_deref()
    }

    fn pinned(&self, key: &str) -> Option<&Pin> {
        self.written.as_ref()?.registries.get(key)
    }
}

/// A registry's pin before and after an update.
#[derive(Debug)]
pub(crate) struct Moved {
    pub(crate) name: String,
    pub(crate) from: Option<String>,
    pub(crate) to: String,
}

impl std::fmt::Display for Moved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { name, from, to } = self;
        match from {
            None => write!(f, "{name}: pinned to {}", short(to)),
            Some(from) if from == to => write!(f, "{name}: {} is current", short(to)),
            Some(from) => write!(f, "{name}: {} → {}", short(from), short(to)),
        }
    }
}

/// The shared store of registry checkouts, filled from phora's git mirrors.
struct Store {
    dir: PathBuf,
    git: GitBackend,
}

/// gens's directory in the user's cache.
pub(crate) fn cache() -> Result<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(dirs::cache_dir)
        .ok_or("no cache directory")?;
    Ok(cache.join("gens"))
}

/// The directory of the store's checkouts.
pub(crate) fn store() -> Result<PathBuf> {
    Ok(cache()?.join("sources"))
}

impl Store {
    fn open() -> Result<Self> {
        let dir = store()?;
        fs::create_dir_all(&dir)?;
        let mirrors = phora::paths::cache_root()?.join("git");
        fs::create_dir_all(&mirrors)?;
        Ok(Self {
            dir,
            git: GitBackend::new(mirrors),
        })
    }

    /// The commit a registry's revision names now.
    fn resolve(&self, name: &str, url: &str, revision: &Revision) -> Result<String> {
        let revision = match revision {
            Revision::Default => RevisionSpec::Default,
            Revision::Branch(branch) => RevisionSpec::Branch(branch.clone()),
            Revision::Tag(tag) => RevisionSpec::Tag(tag.clone()),
            Revision::Commit(commit) => RevisionSpec::Commit(commit.parse()?),
        };
        let resolved = self
            .git
            .resolve(&request(name, url, revision)?, ResolvePolicy::Refresh)
            .map_err(|error| format!("registry {name}: {error}"))?;
        match resolved.revision {
            ResolvedRevision::Commit(commit) => Ok(commit.to_string()),
            ResolvedRevision::WorktreeHead(_) => {
                Err(format!("registry {name}: {url} is not a git repository").into())
            }
        }
    }

    fn holds(&self, commit: &str) -> bool {
        self.dir.join(commit).is_dir()
    }

    /// A commit's directory, exported from the mirror unless the store holds it already. An
    /// export is written aside and moved into place whole, so a reader never sees a partial one.
    fn checkout(&self, name: &str, url: &str, commit: &str) -> Result<PathBuf> {
        let dir = self.dir.join(commit);
        if dir.exists() {
            return Ok(dir);
        }
        let request = request(name, url, RevisionSpec::Commit(commit.parse::<Commit>()?))?;
        let resolved = self
            .git
            .resolve(&request, ResolvePolicy::CachedOnly)
            .or_else(|_| self.git.resolve(&request, ResolvePolicy::Refresh))
            .map_err(|error| format!("registry {name}: {error}"))?;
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

fn request(name: &str, url: &str, revision: RevisionSpec) -> Result<ResolveRequest> {
    Ok(ResolveRequest {
        name: name.parse::<SourceName>()?,
        location: SourceLocation::Git {
            url: url.to_owned(),
        },
        revision,
    })
}
