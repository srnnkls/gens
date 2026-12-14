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
pub(crate) const GENERATED: [&str; 4] = ["files", "glob", "paths", "host"];
/// The repository gens's core library is fetched from, at the tag of the running gens.
const CORE_GIT: &str = "https://github.com/srnnkls/gens";
/// Replaces [`CORE_GIT`], as for a mirror or a local clone.
const CORE_GIT_VARIABLE: &str = "GENS_CORE_GIT";
/// The directory of [`CORE_GIT`] holding gens's core library.
const CORE_DIR: &str = "core";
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

/// gens's core library, as fetched unless `gens.ncl` declares a registry `gens` itself.
fn core() -> Registry {
    Registry::Git {
        url: std::env::var(CORE_GIT_VARIABLE).unwrap_or_else(|_| CORE_GIT.to_owned()),
        revision: Revision::Tag(format!("v{VERSION}")),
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
    let locked = matches!(pins, Pins::Locked | Pins::Offline);
    if let Some(name) = declared
        .keys()
        .find(|key| GENERATED.contains(&key.as_str()))
    {
        return Err(generated_name(&format!("gens.ncl's registry {name}"), name));
    }
    let mut roots = declared.clone();
    roots.entry(CORE.to_owned()).or_insert_with(core);
    if let Some(name) = overrides.keys().find(|name| !roots.contains_key(*name)) {
        return Err(format!("--registry {name}: gens.ncl declares no registry {name}").into());
    }
    let mut resolver = Resolver {
        root,
        fetcher: Fetcher::open(root, pins)?,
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
    if !declared.contains_key(CORE) {
        check_core_pin(resolver.fetcher.tag(CORE), locked)?;
    }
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

/// The walk over the registries, from those `gens.ncl` declares to those they import.
struct Resolver<'a> {
    root: &'a Path,
    fetcher: Fetcher,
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
        if let Some(needed) = &manifest.gens {
            check_version(&key, needed)?;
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

/// Fails unless the running gens is at least the version a registry needs.
fn check_version(key: &str, needed: &str) -> Result<()> {
    let wanted = numeric(needed).ok_or_else(|| {
        format!("registry {key}: `gens = \"{needed}\"` is not a version, as in \"0.1\"")
    })?;
    let running = numeric(VERSION).ok_or("gens has no numeric version")?;
    if running < wanted {
        return Err(
            format!("registry {key} needs gens {needed} or newer; this is gens {VERSION}").into(),
        );
    }
    Ok(())
}

/// Refuses a lock pinning gens's core at a newer gens than this one, which a sync would move
/// back, and, when the pins may not move, at an older one.
fn generated_name(owner: &str, name: &str) -> Box<dyn std::error::Error> {
    format!(
        "{owner}: `{name}` is a package gens writes for each project; name the registry otherwise"
    )
    .into()
}

fn check_core_pin(tag: Option<&str>, locked: bool) -> Result<()> {
    let Some(pinned) = tag.map(|tag| tag.strip_prefix('v').unwrap_or(tag)) else {
        return Ok(());
    };
    let (Some(wanted), Some(running)) = (numeric(pinned), numeric(VERSION)) else {
        return Ok(());
    };
    if wanted > running {
        return Err(format!(
            "{LOCK} pins gens {pinned}, newer than this gens {VERSION}; install gens {pinned}"
        )
        .into());
    }
    if locked && wanted < running {
        return Err(format!(
            "{LOCK} pins gens {pinned}, older than this gens {VERSION}; a sync moves the pin"
        )
        .into());
    }
    Ok(())
}

fn numeric(version: &str) -> Option<Vec<u64>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_pin_from_another_gens_is_refused() {
        assert!(check_core_pin(None, true).is_ok());
        assert!(check_core_pin(Some(&format!("v{VERSION}")), true).is_ok());
        assert!(
            check_core_pin(Some("v99.0.0"), false)
                .is_err_and(|error| error.to_string().contains("install gens 99.0.0"))
        );
        assert!(check_core_pin(Some("v0.0.1"), false).is_ok());
        assert!(
            check_core_pin(Some("v0.0.1"), true)
                .is_err_and(|error| error.to_string().contains("a sync moves the pin"))
        );
    }

    #[test]
    fn an_older_gens_is_refused() {
        assert!(check_version("loqui", "0.1").is_ok());
        assert!(
            check_version("loqui", "99.0")
                .is_err_and(|error| error.to_string().contains("needs gens 99.0"))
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
