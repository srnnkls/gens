//! Finds the registries a project uses: answers what the walk over them asks for, from the disk,
//! from `gens.lock` and from git.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Display;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use gens_git::Store;
use gens_registries::{
    CORE, Contents, Dir, Entries, Graph, Inside, MinVersion, Moved, Pins, Project, Registry,
    RegistryKey, RegistryName, Roots, Scope, Step,
};
use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::ident_quoted;
use semver::Version;

use crate::Result;
use crate::cache;
use crate::corelib;
use crate::data;
use crate::lock;
use crate::nickel::Nickel;
use crate::sources::{self, MANIFEST};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The file a registry is imported by.
pub(crate) const INDEX: &str = "main.ncl";

/// An absolute path as a registry's directory.
pub(crate) fn dir(path: &Path) -> Result<Dir> {
    Ok(path.as_os_str().as_bytes().try_into()?)
}

/// The path of a registry's directory.
pub(crate) fn path(dir: &Dir) -> &Path {
    Path::new(OsStr::from_bytes(dir.as_bytes()))
}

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
    let resolved = loop {
        step = match step {
            Step::Resolve(resolving) => {
                let commit = store.current(resolving.key(), resolving.source())?;
                Step::CheckOut(resolving.resolved(commit))
            }
            Step::CheckOut(checkout) => {
                let found = store.check_out(checkout.key(), checkout.url(), checkout.commit())?;
                checkout.checked_out(dir(&found)?)?
            }
            Step::LookUp(lookup) => {
                let found = store.held(lookup.commit());
                lookup.looked_up(found.as_deref().map(dir).transpose()?)?
            }
            Step::Read(reading) => {
                let contents = contents(reading.key(), path(reading.dir()))?;
                reading.read(contents)?
            }
            Step::Done(resolved) => break resolved,
        };
    };
    lock::change(root, &resolved.lock)?;
    Ok(resolved.graph)
}

/// What a registry's directory holds.
fn contents(key: &RegistryKey, dir: &Path) -> Result<Contents> {
    let manifest = dir.join(MANIFEST);
    let manifest = if manifest.is_file() {
        Nickel::new([])
            .parse(&manifest, sources::manifest)
            .map_err(|error| format!("registry {key}: {error}"))?
    } else {
        sources::Manifest::default()
    };
    Ok(Contents {
        manifest,
        has_index: dir.join(INDEX).is_file(),
    })
}

/// Moves the pins of the named registries `gens.ncl` declares, and of the registries they
/// import, or every pin when none is named, to their revisions' current commits.
pub(crate) fn update(
    root: &Path,
    declared: BTreeMap<RegistryName, Registry>,
    names: BTreeSet<RegistryName>,
) -> Result<Vec<Moved>> {
    let scope = Scope::of(names, &declared)?;
    let before = lock::read(root)?.unwrap_or_default();
    let graph = resolve(root, declared, BTreeMap::new(), Pins::Move(scope.clone()))?;
    Ok(graph.moved(&before, &scope))
}

/// The name a registry's manifest gives it. A git registry is fetched at the commit pinned under
/// its repository's name, else at the one its revision names now, without pinning it.
pub(crate) fn name(root: &Path, registry: &Registry) -> Result<String> {
    let dir = match registry {
        Registry::Git(source) => {
            let key = RegistryKey::from(source.url.repository());
            let store = Store::new(cache::store()?)?;
            let pinned = lock::read(root)?.and_then(|lock| lock.commit(&key, source).cloned());
            let commit = pinned.map_or_else(|| store.current(&key, source), Ok)?;
            let checkout = store.check_out(&key, &source.url, &commit)?;
            source
                .dir
                .as_ref()
                .map_or_else(|| checkout.clone(), |dir| checkout.join(dir.as_str()))
        }
        Registry::Path(path) => root.join(path.as_str()),
    };
    let manifest = dir.join(MANIFEST);
    let name = if manifest.is_file() {
        Nickel::new([]).parse(&manifest, sources::manifest)?.name
    } else {
        None
    };
    let name = name.ok_or_else(|| {
        format!(
            "{}: the registry names itself in {MANIFEST}, as `name = \"loqui\"`",
            dir.display()
        )
    })?;
    Ok(name.to_string())
}

/// The directory each name finds from a package's files, by the package's directory.
pub(crate) type Packages = BTreeMap<(PathBuf, String), PathBuf>;

/// The directory each name the project imports finds, and what each registry's names find.
pub(crate) fn package_map(graph: &Graph) -> (BTreeMap<String, PathBuf>, Packages) {
    let top_level = graph
        .top_level()
        .map(|(key, dir)| (key.to_string(), path(dir).to_owned()))
        .collect();
    let packages = graph
        .imports()
        .map(|import| {
            let importing = (path(import.from).to_owned(), import.name.to_string());
            (importing, path(import.to).to_owned())
        })
        .collect();
    (top_level, packages)
}

/// The registries whose manifest names their entries, by directory, with each entry's own; gens
/// serves the [`index`] of each.
pub(crate) fn indexed(graph: &Graph) -> BTreeMap<&Path, &BTreeMap<String, Inside>> {
    graph
        .iter()
        .filter_map(|(_, found)| match &found.entries {
            Entries::Packages(entries) => Some((path(&found.dir), entries)),
            Entries::Index => None,
        })
        .collect()
}

/// A registry's `main.ncl`: a record importing each entry's.
pub(crate) fn index<'a, D: Display>(
    entries: impl IntoIterator<Item = (&'a String, D)>,
) -> Result<String> {
    let entries: Vec<String> = entries
        .into_iter()
        .map(|(entry, dir)| {
            let file = data::print(&format!("{dir}/{INDEX}"))?;
            Ok(format!(
                "  {} = import {file},\n",
                ident_quoted(Ident::new(entry))
            ))
        })
        .collect::<Result<_>>()?;
    Ok(format!("{{\n{}}}\n", entries.concat()))
}

/// The text of `gens.min_version`: the newest of the minimums the project and its registries name,
/// or a failure when none does.
pub(crate) fn min_version(newest: Option<&MinVersion>) -> Result<String> {
    Ok(match newest {
        Some(newest) => data::print(&newest.to_string())?,
        None => format!(
            "std.fail_with {}",
            data::print(
                &"gens.min_version: neither gens.ncl nor a registry names the oldest gens it allows, as `gens = \"0.3.0\"`"
            )?
        ),
    })
}
