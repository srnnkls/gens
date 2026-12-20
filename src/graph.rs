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
use crate::corelib;
use crate::data;
use crate::fetch::{Fetcher, Moved, Pins, Source};
use crate::nickel::Nickel;
use crate::sources::{self, MANIFEST, Registry, Revision};

/// The name every registry imports gens's core library by.
pub(crate) const CORE: &str = "gens";
/// The packages gens writes for each project, which the core imports by these names.
pub(crate) const GENERATED: [&str; 5] = ["files", "glob", "paths", "host", MIN_VERSION];
/// The package serving `gens.min_version`.
pub(crate) const MIN_VERSION: &str = "min_version";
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
    /// The oldest gens each registry allows, by key, as its manifest names it.
    pub(crate) gens: BTreeMap<String, String>,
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
    if let Some(name) = declared
        .keys()
        .find(|key| GENERATED.contains(&key.as_str()))
    {
        return Err(generated_name(&format!("gens.ncl's registry {name}"), name));
    }
    let mut roots = declared.clone();
    if !roots.contains_key(CORE) {
        roots.insert(CORE.to_owned(), Registry::Path(corelib::dir()?));
    }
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
            check_version(&format!("registry {key}"), needed)?;
            self.graph
                .gens
                .insert(key.clone(), needed.trim().to_owned());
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
                Some((existing, _)) if self.graph.declared.contains(existing) => {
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
    if let Some(name) = names
        .into_iter()
        .flatten()
        .find(|name| !matches!(declared.get(*name), Some(Registry::Git { .. })))
    {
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

/// Fails unless the running gens is at least the oldest gens `subject`, a project or a registry,
/// allows: `needed` is a version, whose missing parts are 0, as `0.2` for 0.2.0.
pub(crate) fn check_version(subject: &str, needed: &str) -> Result<()> {
    let needed = needed.trim();
    let oldest = version(needed).ok_or_else(|| {
        format!("{subject}: `gens = \"{needed}\"` is not a version, as in \"0.3.0\"")
    })?;
    if semver::Version::parse(VERSION)? < oldest {
        return Err(format!(
            "{subject} needs gens >= {needed}, and this is gens {VERSION}; install it, e.g. mise use -g github:srnnkls/gens@{needed}"
        )
        .into());
    }
    Ok(())
}

/// A minimum as a version, its missing parts 0.
fn version(needed: &str) -> Option<semver::Version> {
    [needed, &format!("{needed}.0"), &format!("{needed}.0.0")]
        .into_iter()
        .find_map(|version| semver::Version::parse(version).ok())
}

/// The text of `gens.min_version`: the newest of the minimums the project and its registries name, or
/// a failure when none does.
pub(crate) fn min_version<'a>(minimums: impl IntoIterator<Item = &'a String>) -> Result<String> {
    let newest = minimums
        .into_iter()
        .filter_map(|needed| Some((version(needed.trim())?, needed.trim())))
        .max_by(|(left, _), (right, _)| left.cmp(right));
    Ok(match newest {
        Some((_, needed)) => data::print(&needed)?,
        None => format!(
            "std.fail_with {}",
            data::print(
                &"gens.min_version: neither gens.ncl nor a registry names the oldest gens it allows, as `gens = \"0.3.0\"`"
            )?
        ),
    })
}

fn generated_name(owner: &str, name: &str) -> Box<dyn std::error::Error> {
    format!(
        "{owner}: `{name}` is a package gens writes for each project; name the registry otherwise"
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_gens_and_older_ones_are_admitted() {
        assert!(check_version("loqui", VERSION).is_ok());
        assert!(check_version("loqui", "0.1").is_ok());
        assert!(check_version("loqui", " 0 ").is_ok());
        assert!(check_version("loqui", "0.1.0-rc.1").is_ok());
    }

    #[test]
    fn a_newer_gens_is_needed_by_name() {
        assert!(check_version("this project", "99.0.1").is_err_and(|error| {
            let error = error.to_string();
            error.starts_with("this project needs gens >= 99.0.1, and this is gens ")
                && error.ends_with("; install it, e.g. mise use -g github:srnnkls/gens@99.0.1")
        }));
        assert!(
            check_version("registry loqui", "99")
                .is_err_and(|error| error.to_string().contains("needs gens >= 99,"))
        );
    }

    #[test]
    fn the_newest_minimum_is_needed() {
        let minimums = ["0.2".to_owned(), "0.10.0".to_owned(), "0.9.1".to_owned()];
        assert_eq!(min_version(&minimums).unwrap(), "\"0.10.0\"");
        assert!(min_version(&[]).unwrap().starts_with("std.fail_with"));
    }

    #[test]
    fn a_minimum_is_a_version_without_a_range() {
        for needed in [">=0.1", "0.1, <0.2", "newest", "0.1.0.0"] {
            assert!(
                check_version("loqui", needed)
                    .is_err_and(|error| error.to_string().contains("is not a version"))
            );
        }
    }

    #[test]
    fn a_path_resolves_dots_lexically() {
        assert_eq!(
            normalize(Path::new("/store/abc/core/../base/./x")),
            PathBuf::from("/store/abc/base/x")
        );
    }
}
