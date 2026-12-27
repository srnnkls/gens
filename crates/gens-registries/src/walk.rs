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
    NeedsNewer, NotAVersion, Pin, Pins, Registry, RegistryKey, RegistryName, Reserved, Resolved,
    Revision, Source, Unfit,
};

/// The registries a walk starts from: those `gens.ncl` declares, and gens's core library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    by_name: BTreeMap<RegistryName, Root>,
    declared: BTreeSet<RegistryKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Root {
    BuiltIn,
    Declared(Registry),
    Replaced { dir: Dir, declared: Option<Place> },
}

/// A repository and the directory in it that holds a registry.
type Place = (GitUrl, Option<Inside>);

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

/// What a walk needs next, and the walk that goes on with it.
#[derive(Debug)]
#[must_use]
pub enum Step {
    /// What the source's revision resolves to now.
    Resolve {
        /// The registry.
        key: RegistryKey,
        /// Where it comes from.
        source: Source,
        /// Takes what it resolves to.
        next: Resolving,
    },
    /// The checkout of a commit, fetched if need be.
    CheckOut {
        /// The registry.
        key: RegistryKey,
        /// The repository.
        url: GitUrl,
        /// The commit.
        commit: Commit,
        /// Takes the checkout's directory.
        next: CheckingOut,
    },
    /// The checkout of a commit, if there is one already.
    LookUp {
        /// The commit.
        commit: Commit,
        /// Takes the checkout's directory, if there is one.
        next: LookingUp,
    },
    /// What a registry's directory holds.
    Read {
        /// The registry.
        key: RegistryKey,
        /// The directory.
        dir: Dir,
        /// Takes what it holds.
        next: Reading,
    },
    /// Nothing more than the change to `gens.lock`: every registry is found.
    Done {
        /// The registries the project uses.
        graph: Graph,
        /// What becomes of its `gens.lock`.
        lock: LockChange,
    },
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
    /// A registry's manifest names no version for the oldest gens it works with.
    #[error("registry {key}: {why}")]
    Unreadable {
        /// The registry.
        key: RegistryKey,
        /// What it names.
        why: NotAVersion,
    },
    /// A registry needs a newer gens than the running one.
    #[error("registry {key} {why}")]
    Older {
        /// The registry.
        key: RegistryKey,
        /// Which.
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
        at: Box<Revision>,
        /// The other one's.
        asked: Box<Revision>,
    },
    /// A path of a registry in a git repository leads out of it.
    #[error("registry {0}: `path` leaves the repository; a `git` registry names another")]
    LeavesRepository(RegistryKey),
}

fn generated(name: &RegistryName) -> String {
    format!("`{name}` is a package gens writes for each project; name the registry otherwise")
}

/// The directory of the registry at each place found so far.
#[derive(Debug, Default)]
struct Served {
    declared: BTreeMap<Place, Dir>,
    imported: BTreeMap<Place, Imported>,
}

/// The registry a place was fetched for first.
#[derive(Debug)]
struct Imported {
    key: RegistryKey,
    revision: Revision,
    dir: Dir,
}

impl Served {
    /// The directory that serves the import `key` of a source, none when its place is new.
    fn find(&self, source: &Source, key: &RegistryKey) -> Result<Option<&Dir>, WalkError> {
        let place = place(source);
        if let Some(dir) = self.declared.get(&place) {
            return Ok(Some(dir));
        }
        match self.imported.get(&place) {
            None => Ok(None),
            Some(first) if first.revision == source.revision => Ok(Some(&first.dir)),
            Some(first) => Err(WalkError::Revisions {
                first: first.key.clone(),
                second: key.clone(),
                at: Box::new(first.revision.clone()),
                asked: Box::new(source.revision.clone()),
            }),
        }
    }
}

fn place(source: &Source) -> Place {
    (source.url.clone(), source.dir.clone())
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
        let mut by_name = BTreeMap::from([(RegistryName::from(CORE), Root::BuiltIn)]);
        by_name.extend(
            declared
                .into_iter()
                .map(|(name, registry)| (name, Root::Declared(registry))),
        );
        for (name, root) in &mut by_name {
            if let Some(dir) = replaced.remove(name) {
                let declared = match root {
                    Root::Declared(Registry::Git(source)) => Some(place(source)),
                    Root::Declared(Registry::Path(_)) | Root::BuiltIn | Root::Replaced { .. } => {
                        None
                    }
                };
                *root = Root::Replaced { dir, declared };
            }
        }
        if let Some(name) = replaced.into_keys().next() {
            return Err(WalkError::ReplacesNothing(name));
        }
        Ok(Self {
            by_name,
            declared: keys,
        })
    }

    /// Starts the walk.
    ///
    /// # Errors
    /// A registry that must be pinned is not.
    pub fn walk(self, project: Project) -> Result<Step, WalkError> {
        let walk = Walk {
            lock: Lock::default(),
            graph: Graph {
                core: project.core.clone(),
                registries: BTreeMap::new(),
                declared: self.declared,
            },
            served: Served::default(),
            queue: VecDeque::new(),
            project,
        };
        walk.locate_roots(self.by_name.into_iter())
    }
}

#[derive(Debug)]
struct Walk {
    project: Project,
    lock: Lock,
    graph: Graph,
    served: Served,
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
    resolved: Resolved,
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
                Root::Replaced { dir, declared } => {
                    self = self.keep_pin(&key);
                    if let Some(place) = declared {
                        self.served.declared.insert(place, dir.clone());
                    }
                    dir
                }
                Root::Declared(Registry::Path(path)) => self.project.root.resolve(&path),
                Root::Declared(Registry::Git(source)) => {
                    let by = Importer::Project(rest);
                    return self.fetch(Wanted { key, source, by });
                }
            };
            self = self.root(key, dir.into());
        }
        Ok(self.visit_next())
    }

    fn root(mut self, key: RegistryKey, located: Located) -> Self {
        if key.as_str() == CORE {
            self.graph.core = located.dir.clone();
        }
        self.queue.push_back((key, located));
        self
    }

    fn keep_pin(mut self, key: &RegistryKey) -> Self {
        let written = self.project.written.as_ref();
        if let Some(pin) = written.and_then(|lock| lock.get(key)) {
            self.lock.insert(key.clone(), pin.clone());
        }
        self
    }

    fn visit_next(mut self) -> Step {
        match self.queue.pop_front() {
            Some((key, located)) => Step::Read {
                key: key.clone(),
                dir: located.dir.clone(),
                next: Reading {
                    walk: self,
                    key,
                    located,
                },
            },
            None => self.finish(),
        }
    }

    fn fetch(self, wanted: Wanted) -> Result<Step, WalkError> {
        let written = self.project.written.as_ref();
        let pinned = written.and_then(|lock| lock.resolved(&wanted.key, &wanted.source));
        match (&self.project.pins, pinned) {
            (Pins::Move(scope), Some(_)) if scope.covers(&wanted.key) => Ok(self.resolve(wanted)),
            (Pins::Keep | Pins::Locked | Pins::Move(_), Some(resolved)) => {
                Ok(self.check_out(wanted, resolved))
            }
            (Pins::Offline, Some(resolved)) => Ok(Step::LookUp {
                commit: resolved.commit.clone(),
                next: LookingUp {
                    walk: self,
                    wanted,
                    resolved,
                },
            }),
            (Pins::Keep | Pins::Move(_), None) => Ok(self.resolve(wanted)),
            (Pins::Locked | Pins::Offline, None) => Err(WalkError::NotPinned(wanted.key)),
        }
    }

    fn resolve(self, wanted: Wanted) -> Step {
        Step::Resolve {
            key: wanted.key.clone(),
            source: wanted.source.clone(),
            next: Resolving { walk: self, wanted },
        }
    }

    fn check_out(self, wanted: Wanted, resolved: Resolved) -> Step {
        Step::CheckOut {
            key: wanted.key.clone(),
            url: wanted.source.url.clone(),
            commit: resolved.commit.clone(),
            next: CheckingOut {
                walk: self,
                wanted,
                resolved,
            },
        }
    }

    fn fetched(
        mut self,
        wanted: Wanted,
        resolved: Resolved,
        checkout: Dir,
    ) -> Result<Step, WalkError> {
        let Wanted { key, source, by } = wanted;
        let dir = match &source.dir {
            Some(inside) => checkout.join(inside),
            None => checkout.clone(),
        };
        let located = Located {
            dir: dir.clone(),
            checkout: Some(Checkout {
                dir: checkout,
                resolved: resolved.clone(),
            }),
        };
        let place = place(&source);
        let Source {
            url,
            revision,
            dir: inside,
        } = source;
        let pin = Pin {
            url,
            dir: inside,
            resolved,
        };
        self.lock.insert(key.clone(), pin);
        match by {
            Importer::Project(rest) => {
                self.served.declared.insert(place, dir);
                self.root(key, located).locate_roots(rest)
            }
            Importer::Registry { mut visit, name } => {
                let first = Imported {
                    key: key.clone(),
                    revision,
                    dir: dir.clone(),
                };
                self.served.imported.insert(place, first);
                let walk = self.queue(&visit, key, located);
                visit.found.imports.insert(name, dir);
                walk.locate_imports(visit)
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
            let dir = match registry {
                Registry::Path(path) => {
                    let located = visit.locate(&key, &path)?;
                    let dir = located.dir.clone();
                    self = self.queue(&visit, key, located);
                    dir
                }
                Registry::Git(source) => {
                    let Some(dir) = self.served.find(&source, &key)?.cloned() else {
                        let by = Importer::Registry { visit, name };
                        return self.fetch(Wanted { key, source, by });
                    };
                    dir
                }
            };
            visit.found.imports.insert(name, dir);
        }
        self.graph.registries.insert(visit.key, visit.found);
        Ok(self.visit_next())
    }

    /// Queues the registry in a directory, unless that is read already.
    fn queue(mut self, visit: &Visit, key: RegistryKey, located: Located) -> Self {
        let read = |found: &Found| found.dir == located.dir;
        if !read(&visit.found) && !self.graph.registries.values().any(read) {
            self.queue.push_back((key, located));
        }
        self
    }

    fn finish(self) -> Step {
        let lock = match (self.project.pins, self.project.written) {
            (Pins::Locked | Pins::Offline, _) => LockChange::Keep,
            (Pins::Keep | Pins::Move(_), None) if self.lock.is_empty() => LockChange::Keep,
            (Pins::Keep | Pins::Move(_), Some(_)) if self.lock.is_empty() => LockChange::Remove,
            (Pins::Keep | Pins::Move(_), _) => LockChange::Replace(self.lock),
        };
        Step::Done {
            graph: self.graph,
            lock,
        }
    }
}

/// A walk waiting for what a revision resolves to now.
#[derive(Debug)]
#[must_use]
pub struct Resolving {
    walk: Walk,
    wanted: Wanted,
}

impl Resolving {
    /// Goes on with what it resolves to.
    pub fn resolved(self, resolved: Resolved) -> Step {
        self.walk.check_out(self.wanted, resolved)
    }
}

/// A walk waiting for a commit's checkout.
#[derive(Debug)]
#[must_use]
pub struct CheckingOut {
    walk: Walk,
    wanted: Wanted,
    resolved: Resolved,
}

impl CheckingOut {
    /// Goes on with the checkout's directory.
    ///
    /// # Errors
    /// What the project or a registry declares next cannot be used.
    pub fn checked_out(self, dir: Dir) -> Result<Step, WalkError> {
        self.walk.fetched(self.wanted, self.resolved, dir)
    }
}

/// A walk waiting for a commit's checkout without fetching it.
#[derive(Debug)]
#[must_use]
pub struct LookingUp {
    walk: Walk,
    wanted: Wanted,
    resolved: Resolved,
}

impl LookingUp {
    /// Goes on with the checkout's directory.
    ///
    /// # Errors
    /// There is no checkout, or what the project or a registry declares next cannot be used.
    pub fn looked_up(self, dir: Option<Dir>) -> Result<Step, WalkError> {
        match dir {
            Some(dir) => self.walk.fetched(self.wanted, self.resolved, dir),
            None => Err(WalkError::NotFetched {
                key: self.wanted.key,
                commit: self.resolved.commit,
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
        let gens = match manifest.gens.admit(&walk.project.running) {
            Ok(gens) => gens,
            Err(Unfit::Unreadable(why)) => return Err(WalkError::Unreadable { key, why }),
            Err(Unfit::Older(why)) => return Err(WalkError::Older { key, why }),
        };
        let mut imports = BTreeMap::new();
        if key.as_str() != CORE {
            imports.insert(CORE.into(), walk.graph.core.clone());
        }
        let resolved = checkout.as_ref().map(|checkout| checkout.resolved.clone());
        walk.locate_imports(Box::new(Visit {
            key,
            found: Found {
                dir,
                resolved,
                gens,
                entries,
                imports,
            },
            checkout,
            rest: manifest.registries.into_iter(),
        }))
    }
}
