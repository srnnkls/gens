//! Finds the registries a project uses: answers what the walk over them asks for, from the disk,
//! from `gens.lock` and from git.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gens_git::{Store, StoreError};
use gens_nickel::{INDEX, MANIFEST, lock, manifest_in};
use gens_project::Entry;
use gens_registries::{
    CORE, Contents, Dir, Entries, Graph, Inside, Moved, Naming, Pins, Project, Registry,
    RegistryKey, RegistryName, Roots, Scope, Step,
};
use semver::Version;

use crate::Result;
use crate::cache;
use crate::corelib;
use crate::paths::{dir, of_dir};
use crate::store;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The running gens.
pub(crate) fn running() -> Result<Version> {
    Ok(Version::parse(VERSION).map_err(|error| error.to_string())?)
}

/// Locates every registry the project uses, fetching git registries and writing the pins.
/// `replaced` puts local directories in place of registries `gens.ncl` declares; `pins` says
/// which pins may move.
pub(crate) fn resolve(
    root: &Path,
    declared: BTreeMap<RegistryName, Registry>,
    replaced: BTreeMap<RegistryName, Dir>,
    pins: Pins,
) -> Result<Graph> {
    let core = corelib::path()?;
    let built_in = !declared.contains_key(CORE);
    let roots = Roots::new(declared, replaced)?;
    if built_in {
        corelib::install(&core)?;
    }
    let store = Store::new(cache::store()?)?;
    let mut step = roots.walk(Project {
        root: dir(root)?,
        core: dir(&core)?,
        running: running()?,
        written: lock::read(root)?,
        pins,
    })?;
    loop {
        step = match step {
            Step::Resolve { key, source, next } => match store.current(&key, &source) {
                Ok(resolved) => next.resolved(resolved),
                Err(StoreError::Unmatched { key, why }) => {
                    return Err(next
                        .unmatched()
                        .map_or_else(|| StoreError::Unmatched { key, why }.into(), Into::into));
                }
                Err(error) => return Err(error.into()),
            },
            Step::CheckOut {
                key,
                url,
                commit,
                next,
            } => next.checked_out(dir(&store.check_out(&key, &url, &commit)?)?)?,
            Step::LookUp { commit, next } => {
                let found = store.held(&commit);
                next.looked_up(found.as_deref().map(dir).transpose()?)?
            }
            Step::Read {
                key,
                dir: read,
                next,
            } => next.read(contents(&key, of_dir(&read))?)?,
            Step::Done { graph, lock } => {
                store::change_lock(root, &lock)?;
                return Ok(graph);
            }
        };
    }
}

/// What a registry's directory holds.
fn contents(key: &RegistryKey, dir: &Path) -> Result<Contents> {
    Ok(Contents {
        manifest: manifest_in(dir, &gens_git::forges())
            .map_err(|error| format!("registry {key}: {error}"))?,
        has_index: dir.join(INDEX).is_file(),
    })
}

/// Moves the pins of the named registries `gens.ncl` declares, and of the registries they
/// import, or every pin when none is named, to what their revisions resolve to now. Names a
/// newer version of a registry `gens.ncl` declares, which only an edit there takes.
pub(crate) fn update(
    root: &Path,
    declared: BTreeMap<RegistryName, Registry>,
    names: BTreeSet<RegistryName>,
) -> Result<Vec<Moved>> {
    let scope = Scope::of(names, &declared)?;
    let before = lock::read(root)?.unwrap_or_default();
    let graph = resolve(root, declared, BTreeMap::new(), Pins::Move(scope.clone()))?;
    let pins = lock::read(root)?.unwrap_or_default();
    let store = Store::new(cache::store()?)?;
    let versioned = |key: &RegistryKey| {
        pins.get(key)
            .filter(|pin| graph.declares(key) && pin.resolved.version().is_some())
    };
    graph
        .moved(&before, &scope)
        .into_iter()
        .map(|moved| {
            let newest = match versioned(&moved.key) {
                Some(pin) => store.newest(&moved.key, &pin.url)?,
                None => None,
            };
            Ok(moved.beside(newest))
        })
        .collect()
}

/// The name a registry's manifest gives it. A git registry is fetched for it, without pinning it.
pub(crate) fn name(root: &Path, registry: &Registry) -> Result<RegistryName> {
    let dir = match registry {
        Registry::Git(source) => {
            let store = Store::new(cache::store()?)?;
            let (key, commit) = match lock::read(root)?.unwrap_or_default().naming(source) {
                Naming::Pinned { key, commit } => (key, commit),
                Naming::Current { key } => {
                    let commit = store.current(&key, source)?.commit;
                    (key, commit)
                }
            };
            let checkout = store.check_out(&key, &source.url, &commit)?;
            source
                .dir
                .as_ref()
                .map_or_else(|| checkout.clone(), |dir| checkout.join(dir.as_str()))
        }
        Registry::Path(path) => root.join(path.as_str()),
    };
    let manifest = manifest_in(&dir, &gens_git::forges())?;
    Ok(manifest.name.ok_or_else(|| {
        format!(
            "{}: the registry names itself in {MANIFEST}, as `name = \"loqui\"`",
            dir.display()
        )
    })?)
}

/// The directory each name finds from a package's files, by the package's directory.
pub(crate) type Packages = BTreeMap<(PathBuf, String), PathBuf>;

/// The directory each name the project imports finds, and what each registry's names find.
pub(crate) fn package_map(graph: &Graph) -> (BTreeMap<String, PathBuf>, Packages) {
    let top_level = graph
        .top_level()
        .map(|(key, dir)| (key.to_string(), of_dir(dir).to_owned()))
        .collect();
    let packages = graph
        .imports()
        .map(|import| {
            let importing = (of_dir(import.from).to_owned(), import.name.to_string());
            (importing, of_dir(import.to).to_owned())
        })
        .collect();
    (top_level, packages)
}

/// The registries whose manifest names their entries, by directory, with each entry's own; gens
/// writes the `main.ncl` importing them.
pub(crate) fn indexed(graph: &Graph) -> BTreeMap<&Path, &BTreeMap<String, Inside>> {
    graph
        .iter()
        .filter_map(|(_, found)| match &found.entries {
            Entries::Packages(entries) => Some((of_dir(&found.dir), entries)),
            Entries::Index => None,
        })
        .collect()
}

/// The packages named by the manifests of the registries `gens.ncl` declares.
pub(crate) fn packages(graph: &Graph) -> BTreeSet<Entry> {
    let mut packages = BTreeSet::new();
    for (key, found) in graph.iter().filter(|(key, _)| graph.declares(key)) {
        match &found.entries {
            Entries::Packages(entries) => {
                packages.extend(
                    entries
                        .keys()
                        .map(|name| Entry::of(key.as_str().into(), name)),
                );
            }
            Entries::Index => {}
        }
    }
    packages
}
