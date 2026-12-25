//! Resolves what a project imports, evaluates its `gens.ncl` with it, and declares what the packages
//! write.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use gens_editor::Report;
use gens_files::LookUpError;
use gens_nickel::{
    Error, INDEX, Loaded, MANIFEST, Nickel, Unfilled, data::Unprintable, generated, keep_marks,
    lookup_names, manifest_in, project,
};
use gens_outputs::{Declaration, NotMerged, Overlap, Packages, Places, Proposals, Provenance};
use gens_project::{BadLookup, DECLARATION, FILES, GLOB, Lookups, PATHS};
use gens_registries::{
    Dir, FilePath, Graph, MIN_VERSION, MinVersion, NeedsNewer, NotAVersion, Pins, Registry,
    RegistryName, Unfit,
};

use crate::cache;
use crate::graph;
use crate::host::{self, Access};
use crate::paths;

type Result<T, E = Unevaluated> = std::result::Result<T, E>;

/// Why a project does not evaluate.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unevaluated {
    #[error(transparent)]
    Nickel(#[from] Error),
    #[error("this project: {0}")]
    Unreadable(NotAVersion),
    #[error("this project {0}")]
    Older(NeedsNewer),
    #[error(transparent)]
    Lookup(#[from] BadLookup),
    #[error(transparent)]
    Files(#[from] LookUpError),
    #[error(transparent)]
    Unlisted(#[from] io::Error),
    #[error(transparent)]
    Unprintable(#[from] Unprintable),
    #[error(transparent)]
    NotMerged(#[from] NotMerged),
    #[error(transparent)]
    Overlap(#[from] Box<Overlap>),
    /// Its registries, the cache or the host fail.
    #[error(transparent)]
    Around(#[from] Box<dyn std::error::Error>),
}

impl From<Unfit> for Unevaluated {
    fn from(why: Unfit) -> Self {
        match why {
            Unfit::Unreadable(why) => Self::Unreadable(why),
            Unfit::Older(why) => Self::Older(why),
        }
    }
}

impl Unevaluated {
    /// What Nickel reported, with its places.
    pub(crate) fn report(&self) -> Option<&Report> {
        match self {
            Self::Nickel(error) => error.report(),
            Self::Unreadable(_)
            | Self::Older(_)
            | Self::Lookup(_)
            | Self::Files(_)
            | Self::Unlisted(_)
            | Self::Unprintable(_)
            | Self::NotMerged(_)
            | Self::Overlap(_)
            | Self::Around(_) => None,
        }
    }
}

/// What the package outputs declare, combined, with every seeded unit the project changed kept
/// in sync and the directories their values are written in. `overrides` replaces declared
/// registries with local directories; `pins` says which pins fetching the git registries may
/// move; `drafts` stands in for the text of the Nickel files an editor holds.
pub(crate) fn declaration(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    drafts: &Drafts,
) -> Result<Declaration> {
    let (graph, read, mut loaded) = load(root, overrides, pins, Access::Denied, drafts)?;
    if let Some(unread) = loaded.unread(&read)?
        && !named_by_another(root)
    {
        return Err(Error::from(unread).into());
    }
    let generated = project_dir(root)?;
    let core = paths::of_dir(graph.core());
    let (packages, evaluated) = loaded.packages(core, generated.join("absent"))?;
    let packages = Packages::try_from(packages)?;
    let registries = graph
        .iter()
        .filter(|(key, _)| graph.declares(key))
        .map(|(key, found)| (key.as_str().into(), paths::of_dir(&found.dir).to_owned()))
        .collect();
    let file = root.join(DECLARATION);
    let merged = project::merged(&file, drafts.get(&paths::file(&file)?))?;
    let (outputs, providers) = evaluated.proposals(&registries, &merged)?;
    let provided = providers.into_iter().map(|(package, registry)| {
        let found = graph.get(registry.as_str());
        let commit = found.and_then(|found| found.commit.clone());
        (package, Provenance { registry, commit })
    });
    let proposals = Proposals {
        outputs,
        registries: provided.collect(),
    };
    let written = [FILES, GLOB, PATHS, host::HOST, MIN_VERSION]
        .map(|name| Ok((name.to_owned(), paths::dir(&generated.join(name))?)));
    let places = Places::new(
        paths::dir(root)?,
        graph
            .iter()
            .map(|(key, found)| (key.clone(), found.dir.clone())),
        written.into_iter().collect::<Result<Vec<_>>>()?,
    );
    Ok(packages.declared(&proposals, places)?)
}

/// Whether a Nickel file of the project may import `gens.ncl`, as a package of a registry that
/// merges none of its own does.
fn named_by_another(root: &Path) -> bool {
    gens_files::nickel_names(root, DECLARATION).unwrap_or(true)
}

/// The unsaved text of the Nickel files an editor holds, by path.
pub(crate) type Drafts = BTreeMap<FilePath, String>;

/// A Nickel context resolving the project's imports as gens does, with what it was given: the
/// registries and their indexes, the package map, and the packages serving the project's files
/// and the host.
pub(crate) struct Imports {
    pub(crate) nickel: Nickel,
    pub(crate) graph: Graph,
    /// The directory each name finds from the files gens loads.
    pub(crate) top_level: BTreeMap<String, PathBuf>,
    /// The directory each name finds from a package's files, by the package's directory.
    pub(crate) packages: graph::Packages,
    pub(crate) generated: Vec<Generated>,
    /// The project's files the generated packages hold.
    pub(crate) read: BTreeSet<String>,
}

/// A package gens writes for the project: `files`, `glob`, `paths` or `host`, imported by the
/// core.
pub(crate) struct Generated {
    pub(crate) name: &'static str,
    pub(crate) dir: PathBuf,
    pub(crate) text: String,
}

/// Sets up the imports of the project's `gens.ncl`, with the Nickel files `drafts` holds read
/// from their unsaved text.
pub(crate) fn imports(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    access: Access,
    drafts: &Drafts,
) -> Result<Imports> {
    let (declared, oldest) = declared(root, drafts)?;
    let graph = graph::resolve(root, declared, overrides.clone(), pins)?;
    let mut nickel = Nickel::default();
    for (path, text) in drafts {
        nickel.source(paths::of_file(path), text.clone());
    }
    for (dir, entries) in graph::indexed(&graph) {
        nickel.source(&dir.join(INDEX), generated::index(entries)?);
    }
    let mut sources = vec![root.join(DECLARATION)];
    for (_, found) in &graph {
        sources.extend(self::sources(paths::of_dir(&found.dir))?);
    }
    let lookups = Lookups::try_from(lookup_names(&mut nickel, &sources)?)?;
    let found = gens_files::look_up(root, &lookups)?;
    let host = host::serve(root, access)?;
    let dir = project_dir(root)?;
    let generated: Vec<Generated> = generated::lookups(&found)?
        .into_iter()
        .chain([
            (host::HOST, host),
            (
                MIN_VERSION,
                generated::min_version(graph.needed(oldest.as_ref()))?,
            ),
        ])
        .map(|(name, text)| Generated {
            name,
            dir: dir.join(name),
            text,
        })
        .collect();
    let (mut top_level, mut packages) = graph::package_map(&graph);
    let core = paths::of_dir(graph.core()).to_owned();
    for package in &generated {
        nickel.source(&package.dir.join(INDEX), package.text.clone());
        top_level.insert(package.name.to_owned(), package.dir.clone());
        packages.insert((core.clone(), package.name.to_owned()), package.dir.clone());
    }
    nickel.packages(top_level.clone(), packages.clone());
    Ok(Imports {
        nickel,
        graph,
        top_level,
        packages,
        generated,
        read: lookups.read(&found),
    })
}

/// A registry's Nickel files: its manifest and those under each entry's directory, or every one
/// under the registry when its manifest names no entries.
pub(crate) fn sources(dir: &Path) -> Result<Vec<PathBuf>> {
    let packages = manifest_in(dir, &gens_git::forges())?.packages;
    if packages.is_empty() {
        return Ok(gens_files::nickel_files(dir)?);
    }
    let mut files = vec![dir.join(MANIFEST)];
    for package in packages.values() {
        files.extend(gens_files::nickel_files(&dir.join(package.as_str()))?);
    }
    Ok(files)
}

/// The project's directory in gens's cache, which holds what gens writes for it.
pub(crate) fn project_dir(root: &Path) -> Result<PathBuf> {
    let key = cache::key(root.as_os_str().as_encoded_bytes());
    Ok(cache::dir()?.join("projects").join(key))
}

/// The registries the project uses, the project's files their packages read, and its `gens.ncl`
/// loaded with them.
fn load(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    access: Access,
    drafts: &Drafts,
) -> Result<(Graph, BTreeSet<String>, Loaded)> {
    let mut imports = imports(root, overrides, pins, access, drafts)?;
    for (key, found) in &imports.graph {
        if imports.graph.declares(key) {
            let dir = paths::of_dir(&found.dir);
            keep_marks(&mut imports.nickel, key.as_str(), dir, &sources(dir)?)?;
        }
    }
    let loaded = Loaded::new(imports.nickel, root)?;
    Ok((imports.graph, imports.read, loaded))
}

/// What `gens init` has to fill.
pub(crate) fn unfilled(root: &Path) -> Result<Unfilled> {
    let drafts = Drafts::new();
    let (_, _, loaded) = load(root, &BTreeMap::new(), Pins::Keep, Access::Init, &drafts)?;
    Ok(loaded.unfilled()?)
}

/// The registries the project's `gens.ncl` declares, read without evaluating it.
pub(crate) fn registries(root: &Path) -> Result<BTreeMap<RegistryName, Registry>> {
    Ok(declared(root, &Drafts::new())?.0)
}

/// The registries `gens.ncl` declares and the oldest gens it allows, read from its unsaved text
/// when `drafts` holds it, once the running gens is at least that one.
fn declared(
    root: &Path,
    drafts: &Drafts,
) -> Result<(BTreeMap<RegistryName, Registry>, Option<MinVersion>)> {
    let file = root.join(DECLARATION);
    let (registries, oldest) =
        project::declared(&file, drafts.get(&paths::file(&file)?), &gens_git::forges())?;
    Ok((registries, oldest.admit(&graph::running()?)?))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_registry_naming_its_entries_has_no_other_sources() -> TestResult {
        let dir = tempfile::tempdir()?;
        let below = |names: &[&str]| -> Vec<PathBuf> {
            names.iter().map(|name| dir.path().join(name)).collect()
        };
        for name in ["go/main.ncl", "go/lib/a.ncl", "docs/example.ncl"] {
            gens_files::replace(&dir.path().join(name), "{}")?;
        }
        let every = below(&["docs/example.ncl", "go/lib/a.ncl", "go/main.ncl"]);
        assert_eq!(sources(dir.path())?, every);
        fs::write(dir.path().join(MANIFEST), r#"{ packages.go = "go" }"#)?;
        let named = below(&[MANIFEST, "go/lib/a.ncl", "go/main.ncl"]);
        assert_eq!(sources(dir.path())?, named);
        Ok(())
    }

    #[test]
    fn a_draft_stands_in_for_gens_ncl() -> TestResult {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join(DECLARATION);
        fs::write(&file, r#"{ registries.saved.path = "." }"#)?;
        let draft = r#"{ registries.unsaved.path = "." }"#.to_owned();
        let (registries, _) = declared(dir.path(), &Drafts::from([(paths::file(&file)?, draft)]))?;
        assert_eq!(
            registries.into_keys().collect::<Vec<_>>(),
            ["unsaved".into()]
        );
        Ok(())
    }
}
