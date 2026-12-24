//! The walk from the registries a project declares to all it uses. One source, a repository and
//! the directory in it, is fetched once: a registry `gens.ncl` declares serves every registry
//! importing its source, whatever revision they ask for, and registries asking for one source at
//! different revisions conflict.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque, btree_map};
use alloc::format;
use alloc::string::String;

use semver::Version;

use crate::{
    CORE, Commit, Contents, Dir, Entries, Found, GENERATED, GitUrl, Graph, Inside, LocalPath, Lock,
    MinVersion, NeedsNewer, NotAVersion, Pin, Pins, Registry, RegistryKey, RegistryName, Reserved,
    Revision, Source,
};

/// The registries a walk starts from: those `gens.ncl` declares, and gens's core library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    by_name: BTreeMap<RegistryName, Root>,
    declared: BTreeSet<RegistryKey>,
    sources: Sources,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Root {
    BuiltIn,
    Declared(Registry),
    Replaced(Dir),
}

/// The project a walk is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The directory of its `gens.ncl`.
    pub root: Dir,
    /// The core library the running gens holds.
    pub core: Dir,
    /// The running gens.
    pub running: Version,
    /// Its `gens.lock`, if it has one.
    pub written: Option<Lock>,
    /// Which pins may move.
    pub pins: Pins,
}

/// What a walk waits for next.
#[derive(Debug)]
pub enum Step {
    /// The commit a revision names now.
    Resolve(Resolving),
    /// The checkout of a commit, fetched if need be.
    CheckOut(CheckingOut),
    /// The checkout of a commit, if there is one already.
    LookUp(LookingUp),
    /// What a registry's directory holds.
    Read(Reading),
    /// Nothing: every registry is found.
    Done(Resolved),
}

/// The registries a project uses, and what becomes of its `gens.lock`.
#[derive(Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The registries.
    pub graph: Graph,
    /// The change to `gens.lock`.
    pub lock: LockChange,
}

/// What becomes of a project's `gens.lock`.
#[derive(Debug, PartialEq, Eq)]
pub enum LockChange {
    /// It stays as it is, or stays missing.
    Keep,
    /// It goes, since the project uses no git registry anymore.
    Remove,
    /// It holds these pins.
    Replace(Lock),
}

/// Why a walk stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WalkError {
    /// The project declares a registry by the name of a package gens writes.
    #[error("gens.ncl's registry {name}: {}", generated(.name))]
    DeclaresGenerated {
        /// The name.
        name: RegistryName,
    },
    /// A registry declares another one by the name of a package gens writes.
    #[error("registry {key}: {}", generated(.name))]
    ImportsGenerated {
        /// The declaring registry.
        key: RegistryKey,
        /// The name.
        name: RegistryName,
    },
    /// A registry declares gens's core library.
    #[error(
        "registry {0}: `{CORE}` is gens's core library, which every registry imports; a manifest names the gens it needs as `gens = \"0.1\"`"
    )]
    ImportsCore(RegistryKey),
    /// A directory is to replace a registry the project does not declare.
    #[error("--registry {0}: gens.ncl declares no registry {0}")]
    ReplacesNothing(RegistryName),
    /// A registry lacks a pin, and pins may not move.
    #[error("registry {0} is not pinned in gens.lock; a sync pins it")]
    NotPinned(RegistryKey),
    /// A commit has no checkout, and nothing may be fetched.
    #[error("registry {key}: {} is not fetched yet; a sync fetches it", .commit.short())]
    NotFetched {
        /// The registry.
        key: RegistryKey,
        /// The commit.
        commit: Commit,
    },
    /// A directory holds no registry.
    #[error("registry {key}: {dir} has no main.ncl, and its gens.ncl names no `packages`")]
    NoEntries {
        /// The registry.
        key: RegistryKey,
        /// The directory.
        dir: Dir,
    },
    /// A registry's oldest gens is no version.
    #[error("registry {key}: {why}")]
    Minimum {
        /// The registry.
        key: RegistryKey,
        /// What it names instead.
        why: NotAVersion,
    },
    /// A registry works with newer versions of gens only.
    #[error("registry {key} {why}")]
    TooOld {
        /// The registry.
        key: RegistryKey,
        /// The gens it needs.
        why: NeedsNewer,
    },
    /// Two registries import one source at different revisions.
    #[error(
        "registries {first} and {second} are one source at different revisions, {at} and {asked}"
    )]
    Revisions {
        /// The registry found first.
        first: RegistryKey,
        /// The other one.
        second: RegistryKey,
        /// The first one's revision.
        at: Revision,
        /// The other one's.
        asked: Revision,
    },
    /// A path of a registry in a git repository leads out of it.
    #[error("registry {0}: `path` leaves the repository; a `git` registry names another")]
    LeavesRepository(RegistryKey),
}

fn generated(name: &RegistryName) -> String {
    format!("`{name}` is a package gens writes for each project; name the registry otherwise")
}

/// The registry each source was fetched for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Sources {
    declared: BTreeMap<(GitUrl, Option<Inside>), RegistryKey>,
    imported: BTreeMap<(GitUrl, Option<Inside>), (RegistryKey, Revision)>,
}

impl Sources {
    /// The registry that serves an import, unless its source is new; then `key` serves it.
    fn serving(
        &mut self,
        source: &Source,
        key: &RegistryKey,
    ) -> Result<Option<RegistryKey>, WalkError> {
        let place = (source.url.clone(), source.dir.clone());
        if let Some(declared) = self.declared.get(&place) {
            return Ok(Some(declared.clone()));
        }
        match self.imported.entry(place) {
            btree_map::Entry::Vacant(vacant) => {
                vacant.insert((key.clone(), source.revision.clone()));
                Ok(None)
            }
            btree_map::Entry::Occupied(occupied) => {
                let (first, at) = occupied.get();
                if *at == source.revision {
                    return Ok(Some(first.clone()));
                }
                Err(WalkError::Revisions {
                    first: first.clone(),
                    second: key.clone(),
                    at: at.clone(),
                    asked: source.revision.clone(),
                })
            }
        }
    }
}

impl Roots {
    /// The registries of a project, with the directories that replace some of them.
    ///
    /// # Errors
    /// A declared name is one of [`GENERATED`], or a directory replaces no declared registry.
    pub fn new(
        declared: BTreeMap<RegistryName, Registry>,
        mut replaced: BTreeMap<RegistryName, Dir>,
    ) -> Result<Self, WalkError> {
        let generated = |name: &&RegistryName| GENERATED.contains(&name.as_str());
        if let Some(name) = declared.keys().find(generated) {
            return Err(WalkError::DeclaresGenerated { name: name.clone() });
        }
        let keys = declared.keys().cloned().map(RegistryKey::from).collect();
        let mut sources = Sources::default();
        for (name, registry) in &declared {
            if let Registry::Git(source) = registry {
                let place = (source.url.clone(), source.dir.clone());
                sources.declared.insert(place, name.clone().into());
            }
        }
        let mut by_name = BTreeMap::from([(RegistryName::from(CORE), Root::BuiltIn)]);
        by_name.extend(
            declared
                .into_iter()
                .map(|(name, registry)| (name, Root::Declared(registry))),
        );
        for (name, root) in &mut by_name {
            if let Some(dir) = replaced.remove(name) {
                *root = Root::Replaced(dir);
            }
        }
        if let Some(name) = replaced.into_keys().next() {
            return Err(WalkError::ReplacesNothing(name));
        }
        Ok(Self {
            by_name,
            declared: keys,
            sources,
        })
    }

    /// Starts the walk.
    ///
    /// # Errors
    /// A registry that must be pinned is not.
    pub fn walk(self, project: Project) -> Result<Step, WalkError> {
        let walk = Walk {
            project,
            lock: Lock::default(),
            graph: Graph {
                registries: BTreeMap::new(),
                declared: self.declared,
            },
            sources: self.sources,
            queue: VecDeque::new(),
        };
        walk.locate_roots(self.by_name.into_iter())
    }
}

#[derive(Debug)]
struct Walk {
    project: Project,
    lock: Lock,
    graph: Graph,
    sources: Sources,
    queue: VecDeque<(RegistryKey, Located)>,
}

#[derive(Debug, Clone)]
struct Located {
    dir: Dir,
    checkout: Option<Checkout>,
}

#[derive(Debug, Clone)]
struct Checkout {
    dir: Dir,
    commit: Commit,
}

/// A registry whose imports are being located.
#[derive(Debug)]
struct Visit {
    key: RegistryKey,
    found: Found,
    checkout: Option<Checkout>,
    rest: btree_map::IntoIter<RegistryName, Registry>,
}

/// A git registry to fetch.
#[derive(Debug)]
struct Wanted {
    key: RegistryKey,
    source: Source,
    by: Importer,
}

/// Who declares a registry, with what it declares besides.
#[derive(Debug)]
enum Importer {
    Project(btree_map::IntoIter<RegistryName, Root>),
    Registry {
        visit: Box<Visit>,
        name: RegistryName,
    },
}

impl From<Dir> for Located {
    fn from(dir: Dir) -> Self {
        Self {
            dir,
            checkout: None,
        }
    }
}

impl Visit {
    /// Where a path the registry declares leads, which stays inside the registry's repository.
    fn locate(&self, key: &RegistryKey, path: &LocalPath) -> Result<Located, WalkError> {
        let dir = self.found.dir.resolve(path);
        match &self.checkout {
            Some(checkout) if !checkout.dir.holds(&dir) => {
                Err(WalkError::LeavesRepository(key.clone()))
            }
            checkout => Ok(Located {
                dir,
                checkout: checkout.clone(),
            }),
        }
    }
}

impl Walk {
    fn locate_roots(
        mut self,
        mut rest: btree_map::IntoIter<RegistryName, Root>,
    ) -> Result<Step, WalkError> {
        while let Some((name, root)) = rest.next() {
            let key = RegistryKey::from(name);
            let dir = match root {
                Root::BuiltIn => self.project.core.clone(),
                Root::Replaced(dir) => {
                    self.keep_pin(&key);
                    dir
                }
                Root::Declared(Registry::Path(path)) => self.project.root.resolve(&path),
                Root::Declared(Registry::Git(source)) => {
                    let by = Importer::Project(rest);
                    return self.fetch(Wanted { key, source, by });
                }
            };
            self.queue.push_back((key, dir.into()));
        }
        Ok(self.visit_next())
    }

    fn keep_pin(&mut self, key: &RegistryKey) {
        let written = self.project.written.as_ref();
        if let Some(pin) = written.and_then(|lock| lock.get(key)) {
            self.lock.insert(key.clone(), pin.clone());
        }
    }

    fn visit_next(mut self) -> Step {
        match self.queue.pop_front() {
            Some((key, located)) => Step::Read(Reading {
                walk: self,
                key,
                located,
            }),
            None => Step::Done(self.finish()),
        }
    }

    fn fetch(self, wanted: Wanted) -> Result<Step, WalkError> {
        let written = self.project.written.as_ref();
        let pinned = written
            .and_then(|lock| lock.commit(&wanted.key, &wanted.source))
            .cloned();
        match (&self.project.pins, pinned) {
            (Pins::Move(scope), Some(_)) if scope.covers(&wanted.key) => {
                Ok(Step::Resolve(Resolving { walk: self, wanted }))
            }
            (Pins::Keep | Pins::Locked | Pins::Move(_), Some(commit)) => {
                Ok(Step::CheckOut(CheckingOut {
                    walk: self,
                    wanted,
                    commit,
                }))
            }
            (Pins::Offline, Some(commit)) => Ok(Step::LookUp(LookingUp {
                walk: self,
                wanted,
                commit,
            })),
            (Pins::Keep | Pins::Move(_), None) => {
                Ok(Step::Resolve(Resolving { walk: self, wanted }))
            }
            (Pins::Locked | Pins::Offline, None) => Err(WalkError::NotPinned(wanted.key)),
        }
    }

    fn fetched(mut self, wanted: Wanted, commit: Commit, checkout: Dir) -> Result<Step, WalkError> {
        let Wanted { key, source, by } = wanted;
        let dir = match &source.dir {
            Some(inside) => checkout.join(inside),
            None => checkout.clone(),
        };
        let located = Located {
            dir,
            checkout: Some(Checkout {
                dir: checkout,
                commit: commit.clone(),
            }),
        };
        self.lock.insert(key.clone(), Pin { source, commit });
        match by {
            Importer::Project(rest) => {
                self.queue.push_back((key, located));
                self.locate_roots(rest)
            }
            Importer::Registry { mut visit, name } => {
                let target = self.place(&visit, key, located);
                visit.found.imports.insert(name, target);
                self.locate_imports(visit)
            }
        }
    }

    fn locate_imports(mut self, mut visit: Box<Visit>) -> Result<Step, WalkError> {
        while let Some((name, registry)) = visit.rest.next() {
            match name.reserved() {
                Some(Reserved::Core) => return Err(WalkError::ImportsCore(visit.key)),
                Some(Reserved::Generated) => {
                    let key = visit.key;
                    return Err(WalkError::ImportsGenerated { key, name });
                }
                None => {}
            }
            let key = visit.key.import(&name);
            let target = match registry {
                Registry::Path(path) => {
                    let located = visit.locate(&key, &path)?;
                    self.place(&visit, key, located)
                }
                Registry::Git(source) => {
                    let Some(serving) = self.sources.serving(&source, &key)? else {
                        let by = Importer::Registry { visit, name };
                        return self.fetch(Wanted { key, source, by });
                    };
                    serving
                }
            };
            visit.found.imports.insert(name, target);
        }
        self.graph.registries.insert(visit.key, visit.found);
        Ok(self.visit_next())
    }

    /// The key of the registry in a directory: one read already, or the one now queued as `key`.
    fn place(&mut self, visit: &Visit, key: RegistryKey, located: Located) -> RegistryKey {
        let read = self
            .graph
            .iter()
            .chain([(&visit.key, &visit.found)])
            .filter(|(_, found)| found.dir == located.dir)
            .map(|(key, _)| key)
            .min();
        if let Some(read) = read {
            return read.clone();
        }
        self.queue.push_back((key.clone(), located));
        key
    }

    fn finish(self) -> Resolved {
        let lock = match (self.project.pins, self.project.written) {
            (Pins::Locked | Pins::Offline, _) => LockChange::Keep,
            (Pins::Keep | Pins::Move(_), None) if self.lock.is_empty() => LockChange::Keep,
            (Pins::Keep | Pins::Move(_), Some(_)) if self.lock.is_empty() => LockChange::Remove,
            (Pins::Keep | Pins::Move(_), _) => LockChange::Replace(self.lock),
        };
        Resolved {
            graph: self.graph,
            lock,
        }
    }
}

/// A walk waiting for the commit a revision names now.
#[derive(Debug)]
#[must_use]
pub struct Resolving {
    walk: Walk,
    wanted: Wanted,
}

impl Resolving {
    /// The registry.
    #[must_use]
    pub fn key(&self) -> &RegistryKey {
        &self.wanted.key
    }

    /// Where it comes from.
    #[must_use]
    pub fn source(&self) -> &Source {
        &self.wanted.source
    }

    /// Goes on with the commit.
    pub fn resolved(self, commit: Commit) -> CheckingOut {
        CheckingOut {
            walk: self.walk,
            wanted: self.wanted,
            commit,
        }
    }
}

/// A walk waiting for a commit's checkout.
#[derive(Debug)]
#[must_use]
pub struct CheckingOut {
    walk: Walk,
    wanted: Wanted,
    commit: Commit,
}

impl CheckingOut {
    /// The registry.
    #[must_use]
    pub fn key(&self) -> &RegistryKey {
        &self.wanted.key
    }

    /// The repository.
    #[must_use]
    pub fn url(&self) -> &GitUrl {
        &self.wanted.source.url
    }

    /// The commit.
    #[must_use]
    pub fn commit(&self) -> &Commit {
        &self.commit
    }

    /// Goes on with the checkout's directory.
    ///
    /// # Errors
    /// What the project or a registry declares next cannot be used.
    pub fn checked_out(self, dir: Dir) -> Result<Step, WalkError> {
        self.walk.fetched(self.wanted, self.commit, dir)
    }
}

/// A walk waiting for a commit's checkout without fetching it.
#[derive(Debug)]
#[must_use]
pub struct LookingUp {
    walk: Walk,
    wanted: Wanted,
    commit: Commit,
}

impl LookingUp {
    /// The commit.
    #[must_use]
    pub fn commit(&self) -> &Commit {
        &self.commit
    }

    /// Goes on with the checkout's directory.
    ///
    /// # Errors
    /// There is no checkout, or what the project or a registry declares next cannot be used.
    pub fn looked_up(self, dir: Option<Dir>) -> Result<Step, WalkError> {
        match dir {
            Some(dir) => self.walk.fetched(self.wanted, self.commit, dir),
            None => Err(WalkError::NotFetched {
                key: self.wanted.key,
                commit: self.commit,
            }),
        }
    }
}

/// A walk waiting for what a registry's directory holds.
#[derive(Debug)]
#[must_use]
pub struct Reading {
    walk: Walk,
    key: RegistryKey,
    located: Located,
}

impl Reading {
    /// The registry.
    #[must_use]
    pub fn key(&self) -> &RegistryKey {
        &self.key
    }

    /// Its directory.
    #[must_use]
    pub fn dir(&self) -> &Dir {
        &self.located.dir
    }

    /// Goes on with the directory's contents.
    ///
    /// # Errors
    /// The directory holds no registry this gens can use, or what it declares cannot be used.
    pub fn read(self, contents: Contents) -> Result<Step, WalkError> {
        let Self { walk, key, located } = self;
        let Located { dir, checkout } = located;
        let manifest = contents.manifest;
        let Some(entries) = Entries::of(manifest.packages, contents.has_index) else {
            return Err(WalkError::NoEntries { key, dir });
        };
        let gens = match manifest.gens.as_deref().map(str::parse::<MinVersion>) {
            None => None,
            Some(Err(why)) => return Err(WalkError::Minimum { key, why }),
            Some(Ok(gens)) => match gens.admit(&walk.project.running) {
                Ok(()) => Some(gens),
                Err(why) => return Err(WalkError::TooOld { key, why }),
            },
        };
        let mut imports = BTreeMap::new();
        if key.as_str() != CORE {
            imports.insert(CORE.into(), CORE.into());
        }
        let commit = checkout.as_ref().map(|checkout| checkout.commit.clone());
        walk.locate_imports(Box::new(Visit {
            key,
            found: Found {
                dir,
                commit,
                gens,
                entries,
                imports,
            },
            checkout,
            rest: manifest.registries.into_iter(),
        }))
    }
}
