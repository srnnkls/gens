//! The registries a project uses, each located in a directory: those `gens.ncl` declares, gens's
//! core library, and those each registry's manifest declares in turn. A registry's names are its
//! own: `import base` in loqui finds the registry loqui's manifest calls `base`.
//!
//! One source, a repository and the directory in it, is fetched once: a registry `gens.ncl`
//! declares serves every registry importing its source, whatever revision they ask for, and
//! registries asking for one source at different revisions conflict. A `path` registry inside a
//! git registry is read from the same checkout.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use nickel_lang_core::identifier::Ident;
use nickel_lang_core::pretty::ident_quoted;

use crate::Result;
use crate::data;
use crate::fetch::{Fetcher, LOCK, Moved, Pins, Source};
use crate::nickel::Nickel;
use crate::sources::{self, MANIFEST, Registry, Revision};

/// The name every registry imports gens's core library by.
pub(crate) const CORE: &str = "gens";
/// The packages gens writes for each project, which the core imports by these names.
pub(crate) const GENERATED: [&str; 3] = ["files", "glob", "host"];
/// The repository gens's core library is pinned from, at the tag `gens.lock` pins or, unpinned,
/// at the tag of the running gens.
const CORE_GIT: &str = "https://github.com/srnnkls/gens";
/// A mirror of [`CORE_GIT`] to fetch from, as a local clone; `gens.lock` still names [`CORE_GIT`].
const CORE_GIT_VARIABLE: &str = "GENS_CORE_GIT";
/// The directory of [`CORE_GIT`] holding gens's core library.
const CORE_DIR: &str = "core";
/// The oldest core library this gens reads; an older one places files by `kinds`, not `layouts`.
const CORE_MIN: semver::Version = semver::Version::new(0, 1, 5);
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The file a registry is imported by.
pub(crate) const INDEX: &str = "main.ncl";

/// The registries a project uses. A registry's key is the name `gens.ncl` gives it, or the path
/// of names leading to it, as `loqui/base`.
#[derive(Debug, Default)]
pub(crate) struct Graph {
    /// Each registry's directory, by key.
    pub(crate) dirs: BTreeMap<String, PathBuf>,
    /// The commit each git registry is pinned to, by key.
    pub(crate) commits: BTreeMap<String, String>,
    /// The registries each registry imports, by key: its names for them, and their keys.
    pub(crate) imports: BTreeMap<String, BTreeMap<String, String>>,
    /// The keys of the registries `gens.ncl` declares.
    pub(crate) declared: BTreeSet<String>,
    /// The entries' directories of each registry whose manifest names them, by the registry's
    /// directory; the registry's `main.ncl` is their [`index`].
    pub(crate) indexes: BTreeMap<PathBuf, BTreeMap<String, PathBuf>>,
}

impl Graph {
    /// The directory each name the project imports finds, and per registry directory, the
    /// directory each of its names finds.
    pub(crate) fn package_map(
        &self,
    ) -> (
        BTreeMap<String, PathBuf>,
        BTreeMap<(PathBuf, String), PathBuf>,
    ) {
        let top_level = self
            .dirs
            .iter()
            .filter(|(key, _)| !key.contains('/'))
            .map(|(key, dir)| (key.clone(), dir.clone()))
            .collect();
        let packages = self
            .imports
            .iter()
            .flat_map(|(key, names)| {
                names.iter().map(move |(name, target)| {
                    (
                        (self.dirs[key].clone(), name.clone()),
                        self.dirs[target].clone(),
                    )
                })
            })
            .collect();
        (top_level, packages)
    }
}

/// gens's core library at a tag, as fetched unless `gens.ncl` declares a registry `gens` itself.
fn core(tag: String) -> Registry {
    Registry::Git {
        url: CORE_GIT.to_owned(),
        revision: Revision::Tag(tag),
        dir: Some(CORE_DIR.to_owned()),
    }
}

/// The name a registry's manifest gives it. A git registry is fetched at the revision it names
/// now, without pinning it.
pub(crate) fn name(root: &Path, registry: &Registry) -> Result<String> {
    let dir = match registry {
        Registry::Git { url, revision, dir } => {
            let key = url
                .trim_end_matches('/')
                .rsplit(['/', ':'])
                .next()
                .map_or("registry", |name| name.trim_end_matches(".git"));
            let checkout = Fetcher::open(root, Pins::Keep)?.fetch(
                key,
                &Source {
                    url,
                    revision,
                    dir: dir.as_deref(),
                    mirror: None,
                },
            )?;
            dir.as_ref()
                .map_or_else(|| checkout.dir.clone(), |dir| checkout.dir.join(dir))
        }
        Registry::Path(path) => root.join(path),
    };
    let manifest = dir.join(MANIFEST);
    let name = if manifest.is_file() {
        Nickel::new([]).parse(&manifest, sources::manifest)?.name
    } else {
        None
    };
    name.ok_or_else(|| {
        format!(
            "{}: the registry names itself in {MANIFEST}, as `name = \"loqui\"`",
            dir.display()
        )
        .into()
    })
}

/// Where a registry was found.
struct Located {
    dir: PathBuf,
    /// For a registry inside a git checkout: the checkout and its commit.
    checkout: Option<(PathBuf, String)>,
}

/// Locates every registry the project uses, fetching git registries. `overrides` replaces
/// registries `gens.ncl` declares with local directories; `pins` says which pins may move.
pub(crate) fn resolve(
    root: &Path,
    declared: &BTreeMap<String, Registry>,
    overrides: &BTreeMap<String, PathBuf>,
    pins: Pins,
) -> Result<Graph> {
    if let Some(name) = declared
        .keys()
        .find(|key| GENERATED.contains(&key.as_str()))
    {
        return Err(generated_name(&format!("gens.ncl's registry {name}"), name));
    }
    let keeps_core = !declared.contains_key(CORE)
        && !matches!(&pins, Pins::Refresh(Some(names)) if names.contains(CORE));
    let fetcher = Fetcher::open(root, pins)?;
    let mut roots = declared.clone();
    let core_pin = keeps_core
        .then(|| fetcher.tag(CORE).map(str::to_owned))
        .flatten();
    roots
        .entry(CORE.to_owned())
        .or_insert_with(|| core(core_pin.clone().unwrap_or_else(|| format!("v{VERSION}"))));
    if let Some(name) = overrides.keys().find(|name| !roots.contains_key(*name)) {
        return Err(format!("--registry {name}: gens.ncl declares no registry {name}").into());
    }
    let core = match &roots[CORE] {
        _ if overrides.contains_key(CORE) => Core::default(),
        Registry::Git {
            url,
            revision: Revision::Tag(tag),
            ..
        } if url == CORE_GIT => Core {
            tag: Some(tag.clone()),
            pinned: core_pin,
        },
        _ => Core::default(),
    };
    let mut resolver = Resolver {
        root,
        fetcher,
        core,
        mirror: std::env::var(CORE_GIT_VARIABLE).ok(),
        graph: Graph {
            declared: declared.keys().cloned().collect(),
            ..Graph::default()
        },
        sources: roots
            .iter()
            .filter_map(|(key, registry)| match registry {
                Registry::Git { url, revision, dir } => {
                    Some(((url.clone(), dir.clone()), (key.clone(), revision.clone())))
                }
                Registry::Path(_) => None,
            })
            .collect(),
        queue: VecDeque::new(),
    };
    for (key, registry) in &roots {
        let located = match overrides.get(key) {
            Some(dir) => {
                resolver.fetcher.keep(key);
                Located {
                    dir: dir.clone(),
                    checkout: None,
                }
            }
            None => resolver.locate(key, registry, None)?,
        };
        resolver.queue.push_back((key.clone(), located));
    }
    while let Some((key, located)) = resolver.queue.pop_front() {
        resolver.visit(key, &located)?;
    }
    resolver.fetcher.finish()?;
    Ok(resolver.graph)
}

/// gens's core library as the walk finds it.
#[derive(Debug, Default)]
struct Core {
    /// The tag of gens's repository it is fetched at, unless another repository or a local
    /// directory replaces it.
    tag: Option<String>,
    /// The tag `gens.lock` pins it at, when this walk keeps that pin.
    pinned: Option<String>,
}

/// The walk over the registries, from those `gens.ncl` declares to those they import.
struct Resolver<'a> {
    root: &'a Path,
    fetcher: Fetcher,
    core: Core,
    /// The repository [`CORE_GIT`] is fetched from instead.
    mirror: Option<String>,
    graph: Graph,
    /// The registry fetched for each source, a repository and a directory in it, and the
    /// revision it was asked for.
    sources: BTreeMap<(String, Option<String>), (String, Revision)>,
    queue: VecDeque<(String, Located)>,
}

impl Resolver<'_> {
    /// Adds a located registry to the graph and queues the registries its manifest declares.
    fn visit(&mut self, key: String, located: &Located) -> Result<()> {
        let dir = &located.dir;
        let manifest = match dir.join(MANIFEST) {
            path if path.is_file() => Nickel::new([])
                .parse(&path, sources::manifest)
                .map_err(|error| format!("registry {key}: {error}"))?,
            _ => sources::Manifest::default(),
        };
        if !manifest.packages.is_empty() {
            self.graph
                .indexes
                .insert(dir.clone(), manifest.packages.clone());
        } else if !dir.join(INDEX).is_file() {
            return Err(format!(
                "registry {key}: {} has no {INDEX}, and its {MANIFEST} names no `packages`",
                dir.display()
            )
            .into());
        }
        if let Some((_, commit)) = &located.checkout {
            self.graph.commits.insert(key.clone(), commit.clone());
        }
        self.graph.dirs.insert(key.clone(), dir.clone());
        if key == CORE {
            check_core(&self.core, manifest.gens.as_deref())?;
        } else if let Some(needed) = &manifest.gens {
            check_version(&key, needed, None)?;
        }
        let mut imports = BTreeMap::new();
        if key != CORE {
            imports.insert(CORE.to_owned(), CORE.to_owned());
        }
        for (name, registry) in manifest.registries {
            if name == CORE {
                return Err(format!(
                    "registry {key}: `{CORE}` is gens's core library, which every registry imports; a manifest names the gens it needs as `gens = \"0.1\"`"
                )
                .into());
            }
            if GENERATED.contains(&name.as_str()) {
                return Err(generated_name(&format!("registry {key}"), &name));
            }
            let target = self.import(format!("{key}/{name}"), &registry, located)?;
            imports.insert(name, target);
        }
        self.graph.imports.insert(key, imports);
        Ok(())
    }

    /// The key of the registry an import finds: one already fetched from the same source, or
    /// one queued under `key`.
    fn import(&mut self, key: String, registry: &Registry, parent: &Located) -> Result<String> {
        if let Registry::Git { url, revision, dir } = registry {
            let source = (url.clone(), dir.clone());
            match self.sources.get(&source) {
                Some((existing, _))
                    if self.graph.declared.contains(existing) || existing == CORE =>
                {
                    return Ok(existing.clone());
                }
                Some((existing, asked)) if asked == revision => return Ok(existing.clone()),
                Some((existing, asked)) => {
                    return Err(format!(
                        "registries {existing} and {key} are one source at different revisions, {} and {}",
                        describe(asked),
                        describe(revision)
                    )
                    .into());
                }
                None => {
                    self.sources.insert(source, (key.clone(), revision.clone()));
                }
            }
        }
        let located = self.locate(&key, registry, Some(parent))?;
        if let Some((existing, _)) = self.graph.dirs.iter().find(|(_, dir)| **dir == located.dir) {
            return Ok(existing.clone());
        }
        self.queue.push_back((key.clone(), located));
        Ok(key)
    }

    /// A registry's directory: a fetched checkout's, or a path's, which a registry inside a git
    /// checkout resolves within that checkout.
    fn locate(
        &mut self,
        key: &str,
        registry: &Registry,
        parent: Option<&Located>,
    ) -> Result<Located> {
        match (registry, parent) {
            (Registry::Git { url, revision, dir }, _) => {
                let checkout = self.fetcher.fetch(
                    key,
                    &Source {
                        url,
                        revision,
                        dir: dir.as_deref(),
                        mirror: self.mirror.as_deref().filter(|_| url == CORE_GIT),
                    },
                )?;
                Ok(Located {
                    dir: dir
                        .as_ref()
                        .map_or_else(|| checkout.dir.clone(), |dir| checkout.dir.join(dir)),
                    checkout: Some((checkout.dir, checkout.commit)),
                })
            }
            (Registry::Path(path), None) => Ok(Located {
                dir: normalize(&self.root.join(path)),
                checkout: None,
            }),
            (Registry::Path(path), Some(parent)) => {
                let dir = normalize(&parent.dir.join(path));
                match &parent.checkout {
                    Some((checkout, _)) if !dir.starts_with(checkout) => Err(format!(
                        "registry {key}: `path` leaves the repository; a `git` registry names another"
                    )
                    .into()),
                    checkout => Ok(Located {
                        dir,
                        checkout: checkout.clone(),
                    }),
                }
            }
        }
    }
}

/// Moves the pins of the named registries `gens.ncl` declares, and of the registries they
/// import, or every pin, to their revisions' current commits.
pub(crate) fn update(
    root: &Path,
    declared: &BTreeMap<String, Registry>,
    names: Option<&BTreeSet<String>>,
) -> Result<Vec<Moved>> {
    if let Some(name) = names.into_iter().flatten().find(|name| {
        name.as_str() != CORE && !matches!(declared.get(*name), Some(Registry::Git { .. }))
    }) {
        return Err(format!("gens.ncl declares no git registry {name}").into());
    }
    let before = Fetcher::open(root, Pins::Keep)?.before();
    let graph = resolve(
        root,
        declared,
        &BTreeMap::new(),
        Pins::Refresh(names.cloned()),
    )?;
    Ok(graph
        .commits
        .into_iter()
        .filter(|(key, _)| {
            names.is_none_or(|names| {
                names.iter().any(|name| {
                    key == name
                        || key
                            .strip_prefix(name.as_str())
                            .is_some_and(|rest| rest.starts_with('/'))
                })
            })
        })
        .map(|(name, to)| Moved {
            from: before.get(&name).cloned(),
            to,
            name,
        })
        .collect())
}

/// A path with `.` and `..` resolved lexically.
/// A registry's `main.ncl`: a record importing each entry's.
pub(crate) fn index(packages: &BTreeMap<String, PathBuf>) -> Result<String> {
    let entries: Vec<String> = packages
        .iter()
        .map(|(entry, dir)| {
            let file = data::print(&format!("{}/{INDEX}", dir.display()))?;
            Ok(format!(
                "  {} = import {file},\n",
                ident_quoted(Ident::new(entry))
            ))
        })
        .collect::<Result<_>>()?;
    Ok(format!("{{\n{}}}\n", entries.concat()))
}

fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

fn describe(revision: &Revision) -> String {
    match revision {
        Revision::Default => "the default branch".to_owned(),
        Revision::Branch(name) => format!("branch {name}"),
        Revision::Tag(name) => format!("tag {name}"),
        Revision::Commit(name) => format!("rev {name}"),
    }
}

fn generated_name(owner: &str, name: &str) -> Box<dyn std::error::Error> {
    format!(
        "{owner}: `{name}` is a package gens writes for each project; name the registry otherwise"
    )
    .into()
}

/// Fails unless the running gens reads gens's core library: the core's manifest admits it, or
/// for a tagged core without one, the running gens is at least the core's release; and the core
/// is at least [`CORE_MIN`].
fn check_core(core: &Core, needed: Option<&str>) -> Result<()> {
    let version = core
        .tag
        .as_deref()
        .and_then(|tag| semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok());
    let needed = match (needed, &version) {
        (Some(needed), _) => Some(needed.to_owned()),
        (None, Some(version)) => Some(version.to_string()),
        (None, None) => None,
    };
    if let Some(needed) = needed {
        check_version(CORE, &needed, core.pinned.as_deref())?;
    }
    match (version, core.pinned.as_deref()) {
        (Some(version), Some(tag)) if version < CORE_MIN => Err(format!(
            "registry {CORE} ({LOCK}: {tag}) is older than {CORE_MIN}, the oldest core this gens {VERSION} reads; install a gens that reads it, or run `gens update gens` to pin this gens's core"
        )
        .into()),
        (Some(version), None) if version < CORE_MIN => Err(format!(
            "registry {CORE} is core {version}, older than {CORE_MIN}, the oldest core this gens {VERSION} reads"
        )
        .into()),
        _ => Ok(()),
    }
}

/// Fails unless the running gens is in the range a registry needs: a version without an operator,
/// as `0.1`, is the oldest gens, and comparators with operators a range, as `>=0.3, <0.4`. `pinned` is the tag
/// `gens.lock` pins gens's core library at.
fn check_version(key: &str, needed: &str, pinned: Option<&str>) -> Result<()> {
    let needed = needed.trim();
    let bare = !needed.contains(',') && minimum(needed);
    let requirement = needed
        .split(',')
        .map(|comparator| match comparator.trim() {
            comparator if minimum(comparator) => format!(">={comparator}"),
            comparator => comparator.to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let range = semver::VersionReq::parse(&requirement).map_err(|_| {
        format!(
            "registry {key}: `gens = \"{needed}\"` is not a version, as in \"0.1\", or a range, as in \">=0.3, <0.4\""
        )
    })?;
    let running = semver::Version::parse(VERSION)?;
    if range.matches(&running) {
        return Ok(());
    }
    let needs = if bare {
        format!("{needed} or newer")
    } else {
        needed.to_owned()
    };
    let install = if bare {
        "a newer gens"
    } else {
        "a gens in that range"
    };
    Err(match pinned {
        Some(tag) => format!(
            "registry {key} ({LOCK}: {tag}) needs gens {needs}, and this is gens {VERSION}; install {install}"
        ),
        None => format!("registry {key} needs gens {needs}; this is gens {VERSION}"),
    }
    .into())
}

/// Whether a comparator is a version without an operator, which names the oldest gens.
fn minimum(comparator: &str) -> bool {
    comparator.starts_with(|c: char| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(tag: Option<&str>, pinned: bool) -> Core {
        Core {
            tag: tag.map(str::to_owned),
            pinned: tag.filter(|_| pinned).map(str::to_owned),
        }
    }

    #[test]
    fn a_bare_version_is_the_oldest_gens() {
        assert!(check_version("loqui", "0.1", None).is_ok());
        assert!(check_version("loqui", VERSION, None).is_ok());
        assert!(check_version("loqui", "99.0", None).is_err_and(|error| {
            error
                .to_string()
                .starts_with("registry loqui needs gens 99.0 or newer; this is gens ")
        }));
    }

    #[test]
    fn a_version_without_an_operator_is_the_oldest_gens_whatever_its_form() {
        assert!(check_version("loqui", "0.2.0-rc.1", None).is_ok());
        assert!(check_version("loqui", " 0.1 ", None).is_ok());
        assert!(
            check_version("loqui", " 99.0 ", None)
                .is_err_and(|error| error.to_string().contains("needs gens 99.0 or newer;"))
        );
        assert!(check_version("loqui", "0.2.0-rc.1, <99", None).is_ok());
    }

    #[test]
    fn a_range_admits_the_gens_inside_it() {
        assert!(check_version("loqui", &format!(">={VERSION}, <99"), None).is_ok());
        assert!(check_version("loqui", ">=99.0", None).is_err_and(|error| {
            error
                .to_string()
                .starts_with("registry loqui needs gens >=99.0; this is gens ")
        }));
        assert!(
            check_version("loqui", "<0.1", None)
                .is_err_and(|error| error.to_string().contains("needs gens <0.1;"))
        );
        assert!(
            check_version("loqui", "newest", None)
                .is_err_and(|error| error.to_string().contains("is not a version"))
        );
    }

    #[test]
    fn a_pinned_core_needing_a_newer_gens_names_the_install() {
        assert!(
            check_version(CORE, "99.0", Some("v99.0.0")).is_err_and(|error| error
                .to_string()
                .starts_with(
                    "registry gens (gens.lock: v99.0.0) needs gens 99.0 or newer, and this is gens "
                )
                && error.to_string().ends_with("; install a newer gens"))
        );
    }

    #[test]
    fn a_core_without_a_manifest_needs_its_own_release_or_newer() {
        assert!(check_core(&core(Some(&format!("v{VERSION}")), true), None).is_ok());
        assert!(check_core(&core(Some(&format!("v{CORE_MIN}")), true), None).is_ok());
        assert!(
            check_core(&core(Some("v99.0.0"), true), None)
                .is_err_and(|error| error.to_string().contains("needs gens 99.0.0 or newer,"))
        );
        assert!(check_core(&core(None, false), None).is_ok());
    }

    #[test]
    fn a_core_older_than_the_oldest_read_is_refused() {
        assert!(
            check_core(&core(Some("v0.1.4"), true), None).is_err_and(|error| error
                .to_string()
                .starts_with("registry gens (gens.lock: v0.1.4) is older than 0.1.5"))
        );
        assert!(
            check_core(&core(Some("v0.1.4"), false), None).is_err_and(|error| error
                .to_string()
                .contains("is core 0.1.4, older than 0.1.5"))
        );
    }

    #[test]
    fn a_path_resolves_dots_lexically() {
        assert_eq!(
            normalize(Path::new("/store/abc/core/../base/./x")),
            PathBuf::from("/store/abc/base/x")
        );
    }
}
