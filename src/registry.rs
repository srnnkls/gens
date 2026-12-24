//! Evaluates the project's `gens.ncl` with Nickel and reads what each package output declares.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use gens_files::LookUpError;
use gens_outputs::{Claims, Declaration, Output, Overlap, Places, Provenance, Provider};
use gens_project::{BadLookup, Entry, FILES, GLOB, Lookups, PATHS};
use gens_registries::{
    CORE, Dir, Graph, MIN_VERSION, MinVersion, NeedsNewer, NotAVersion, Pins, Registry,
    RegistryName,
};
use nickel_lang_core::ast::Ast;
use nickel_lang_core::eval::value::NickelValue;

use crate::cache;
use crate::data::Unprintable;
use crate::defaults;
use crate::error::Error;
use crate::files;
use crate::graph;
use crate::host::{self, Access};
use crate::nickel::Nickel;
use crate::outputs::{Evaluation, packages, placement};
use crate::project;
use crate::proposals::proposals;
use crate::report::Report;
use crate::sources::{self, MANIFEST};
use crate::unread;
use crate::unset::{Unfilled, Unset, unset, without};

pub(crate) const DECLARATION: &str = "gens.ncl";
/// The field of a package that names the values it writes into which files.
pub(crate) const OUTPUTS: &str = "outputs";
pub(crate) const REQUIRES: &str = "requires";
/// The field of `gens.ncl` that sets the layouts' options.
pub(crate) const LAYOUTS_FIELD: &str = "layouts";

type Result<T, E = Unevaluated> = std::result::Result<T, E>;

/// Why a project does not evaluate.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unevaluated {
    #[error(transparent)]
    Nickel(#[from] Error),
    #[error("this project: {0}")]
    Version(#[from] NotAVersion),
    #[error("this project {0}")]
    Older(#[from] NeedsNewer),
    #[error(transparent)]
    Lookup(#[from] BadLookup),
    #[error(transparent)]
    Files(#[from] LookUpError),
    #[error(transparent)]
    Unlisted(#[from] io::Error),
    #[error(transparent)]
    Unprintable(#[from] Unprintable),
    #[error("gens.ncl leaves values to set:\n  {}", .0.join("\n  "))]
    Unset(Vec<String>),
    #[error("{package} requires {required}, which gens.ncl does not merge")]
    NotMerged { package: String, required: String },
    #[error(transparent)]
    Overlap(#[from] Box<Overlap>),
    /// Its registries, the cache or the host fail.
    #[error(transparent)]
    Around(#[from] Box<dyn std::error::Error>),
}

impl Unevaluated {
    /// What Nickel reported, with its places.
    pub(crate) fn report(&self) -> Option<&Report> {
        match self {
            Self::Nickel(Error::Reported(report)) => Some(report),
            _ => None,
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
    let Loaded {
        mut nickel,
        graph,
        declaration,
        read,
    } = load(root, overrides, pins, Access::Denied, drafts)?;
    if let Some(unread) = unread::refusal(&mut nickel, root, &declaration, &read)?
        && !named_by_another(root)
    {
        return Err(Error::from(unread).into());
    }
    let (absent, unset): (Vec<Unset>, Vec<Unset>) = unset(&mut nickel, declaration.clone())?
        .into_iter()
        .partition(Unset::may_stay_absent);
    if !unset.is_empty() {
        let unset = unset.iter().map(Unset::to_string).collect();
        return Err(Unevaluated::Unset(unset));
    }
    let absent: Vec<&Unset> = absent.iter().collect();
    let generated = project_dir(root)?;
    let left_out = generated.join("absent");
    let declaration = without(
        &mut nickel,
        &left_out.join("absent.ncl"),
        declaration,
        &absent,
    )?;
    let place = placement(&mut nickel, &declaration, graph::path(graph.core()))?;
    let declared = packages(&mut nickel, declaration.clone(), &place, Evaluation::Whole)?;
    for (name, package) in &declared {
        if let Some(required) = package
            .requires
            .iter()
            .find(|required| !declared.contains_key(*required))
        {
            return Err(Unevaluated::NotMerged {
                package: name.clone(),
                required: required.clone(),
            });
        }
    }
    let registries: BTreeMap<RegistryName, PathBuf> = graph
        .iter()
        .filter(|(key, _)| graph.declares(key))
        .map(|(key, found)| (key.as_str().into(), graph::path(&found.dir).to_owned()))
        .collect();
    let merged = merged(root, drafts)?;
    let (proposed, providers) = proposals(&mut nickel, &registries, &merged, &declaration)?;
    let provided: Vec<&Unset> = absent
        .iter()
        .copied()
        .filter(|unset| providers.contains_key(unset.path.first()))
        .collect();
    let proposed = without(
        &mut nickel,
        &left_out.join("proposed.ncl"),
        proposed,
        &provided,
    )?;
    let proposed: Vec<Output> = packages(&mut nickel, proposed, &place, Evaluation::Partial)?
        .into_values()
        .flat_map(|package| package.outputs)
        .collect();
    let mut dirs: BTreeMap<String, PathBuf> = graph
        .iter()
        .map(|(key, found)| (key.to_string(), graph::path(&found.dir).to_owned()))
        .collect();
    if let Some(core) = dirs.remove(CORE) {
        dirs.insert("core".to_owned(), core);
    }
    for name in [FILES, GLOB, PATHS, host::HOST, MIN_VERSION] {
        dirs.insert(name.to_owned(), generated.join(name));
    }
    let places = Places {
        root: root.to_owned(),
        dirs,
    };
    let claims: Vec<Claims> = declared
        .into_values()
        .flat_map(|package| package.outputs)
        .map(|output| {
            let registry = providers
                .get(output.origin.package())
                .map(|registry| Provenance {
                    registry: registry.clone(),
                    commit: graph
                        .get(registry.as_str())
                        .and_then(|found| found.commit.clone()),
                });
            output.claims(registry.as_ref().map(|registry| Provider {
                registry,
                proposed: &proposed,
                places: &places,
            }))
        })
        .collect();
    Ok(Declaration::combine(claims, places)?)
}

/// Whether a Nickel file of the project may import `gens.ncl`, as a package of a registry that
/// merges none of its own does.
fn named_by_another(root: &Path) -> bool {
    gens_files::nickel_names(root, DECLARATION).unwrap_or(true)
}

/// The unsaved text of files an editor holds, by path.
pub(crate) type Drafts = BTreeMap<PathBuf, String>;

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
    let mut nickel = Nickel::new([]);
    for (path, text) in drafts {
        if path.extension().is_some_and(|extension| extension == "ncl") {
            nickel.source(path, text.clone());
        }
    }
    for (dir, entries) in graph::indexed(&graph) {
        nickel.source(&dir.join(graph::INDEX), graph::index(entries)?);
    }
    let mut sources = vec![root.join(DECLARATION)];
    for (_, found) in &graph {
        sources.extend(self::sources(graph::path(&found.dir))?);
    }
    let lookups = Lookups::try_from(files::named(&mut nickel, &sources)?)?;
    let found = gens_files::look_up(root, &lookups)?;
    let host = host::serve(root, access)?;
    let dir = project_dir(root)?;
    let needed = graph.iter().filter_map(|(_, found)| found.gens.as_ref());
    let generated: Vec<Generated> = files::packages(&found)?
        .into_iter()
        .chain([
            (host::HOST, host),
            (
                MIN_VERSION,
                graph::min_version(MinVersion::newest(oldest.iter().chain(needed)))?,
            ),
        ])
        .map(|(name, text)| Generated {
            name,
            dir: dir.join(name),
            text,
        })
        .collect();
    let (mut top_level, mut packages) = graph::package_map(&graph);
    let core = graph::path(graph.core()).to_owned();
    for package in &generated {
        nickel.source(&package.dir.join(graph::INDEX), package.text.clone());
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
    let packages = sources::manifest_in(dir, &gens_git::forges())?.packages;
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

struct Loaded {
    nickel: Nickel,
    graph: Graph,
    declaration: NickelValue,
    read: BTreeSet<String>,
}

/// The project's `gens.ncl`, unevaluated, with the registries it uses and the project's files
/// their packages read.
fn load(
    root: &Path,
    overrides: &BTreeMap<RegistryName, Dir>,
    pins: Pins,
    access: Access,
    drafts: &Drafts,
) -> Result<Loaded> {
    let Imports {
        mut nickel,
        graph,
        read,
        ..
    } = imports(root, overrides, pins, access, drafts)?;
    for (key, found) in &graph {
        if graph.declares(key) {
            let dir = graph::path(&found.dir);
            defaults::keep_marks(&mut nickel, key.as_str(), dir, &sources(dir)?)?;
        }
    }
    let declaration = nickel
        .load(&root.join(DECLARATION))
        .map_err(Error::of_declaration)?;
    Ok(Loaded {
        nickel,
        graph,
        declaration,
        read,
    })
}

/// What `gens init` has to fill.
pub(crate) fn unfilled(root: &Path) -> Result<Unfilled> {
    let Loaded {
        mut nickel,
        declaration,
        ..
    } = load(
        root,
        &BTreeMap::new(),
        Pins::Keep,
        Access::Init,
        &Drafts::new(),
    )?;
    let unset = unset(&mut nickel, declaration)?;
    Ok(Unfilled { nickel, unset })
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
    let path = root.join(DECLARATION);
    let mut nickel = Nickel::new([]);
    let forges = gens_git::forges();
    let read = |ast: &Ast<'_>| {
        let registries = sources::project(ast, &forges)?;
        Ok((registries, sources::manifest(ast, &forges)?.gens))
    };
    let (registries, oldest) = match drafts.get(&path) {
        Some(text) => nickel.parse_text(&path, text.clone(), read),
        None => nickel.parse(&path, read),
    }
    .map_err(Error::of_declaration)?
    .map_err(Error::Manifest)?;
    let oldest = oldest
        .map(|oldest: String| oldest.parse::<MinVersion>())
        .transpose()?;
    if let Some(oldest) = &oldest {
        oldest.admit(&graph::running()?)?;
    }
    Ok((registries, oldest))
}

/// The registry entries `gens.ncl` merges at its top level, read from its unsaved text when
/// `drafts` holds it.
fn merged(root: &Path, drafts: &Drafts) -> Result<BTreeSet<Entry>> {
    let path = root.join(DECLARATION);
    let mut nickel = Nickel::new([]);
    let merged = match drafts.get(&path) {
        Some(text) => nickel.parse_text(&path, text.clone(), project::merged),
        None => nickel.parse(&path, project::merged),
    };
    Ok(merged.map_err(Error::of_declaration)?)
}
