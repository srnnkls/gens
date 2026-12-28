//! The walk, driven with made-up answers in place of repositories and files.

#![cfg(test)]

use std::collections::BTreeMap;

use gens_registries::{
    Commit, Contents, Dir, GitUrl, Graph, Lock, LockChange, Manifest, Oldest, Pin, Pins, Project,
    Ref, Registry, RegistryName, Resolution, Resolved as At, Revision, Roots, Scope, Source, Step,
    WalkError,
};

const NOTHING: [&str; 0] = [];
const OLD: &str = "0000000000000000000000000000000000000000";
const NEW: &str = "1111111111111111111111111111111111111111";

fn dir(path: &str) -> Dir {
    path.as_bytes().try_into().unwrap()
}

fn commit(id: &str) -> Commit {
    id.parse().unwrap()
}

fn path(path: &str) -> Registry {
    Registry::Path(path.into())
}

fn source(repository: &str, revision: Revision) -> Source {
    Source {
        url: GitUrl::from(format!("https://example.com/{repository}")),
        revision,
        dir: None,
    }
}

fn git(repository: &str) -> Registry {
    Registry::Git(source(repository, Revision::Ref(Ref::Default)))
}

fn branch(repository: &str, name: &str) -> Registry {
    let named = Ref::Branch(name.to_owned());
    Registry::Git(source(repository, Revision::Ref(named)))
}

fn version(repository: &str, range: &str) -> Registry {
    Registry::Git(source(
        repository,
        Revision::Version(range.parse().unwrap()),
    ))
}

/// What a revision resolves to at a commit, `OLD` being tagged v0.2.0 and `NEW` v0.3.0.
fn at(revision: Revision, id: &str) -> At {
    let resolution = match revision {
        Revision::Ref(named) => Resolution::Ref(named),
        Revision::Version(range) => {
            let tag = if id == OLD { "v0.2.0" } else { "v0.3.0" };
            let tag = tag.to_owned();
            Resolution::Version { range, tag }
        }
    };
    At {
        resolution,
        commit: commit(id),
    }
}

fn within(repository: &str, inside: &str) -> Registry {
    Registry::Git(Source {
        dir: Some(inside.to_owned().try_into().unwrap()),
        ..source(repository, Revision::Ref(Ref::Default))
    })
}

fn named<const N: usize>(registries: [(&str, Registry); N]) -> BTreeMap<RegistryName, Registry> {
    registries
        .into_iter()
        .map(|(name, registry)| (name.into(), registry))
        .collect()
}

fn pinned<const N: usize>(pins: [(&str, Registry, &str); N]) -> Lock {
    let pins = pins.map(|(key, registry, id)| match registry {
        Registry::Git(source) => (
            key.into(),
            Pin {
                url: source.url,
                dir: source.dir,
                resolved: at(source.revision, id),
            },
        ),
        Registry::Path(_) => panic!("{key} is no git registry"),
    });
    BTreeMap::from(pins).into()
}

#[derive(Debug)]
struct Resolved {
    graph: Graph,
    lock: LockChange,
}

/// A project below `/work`, and what its registries answer.
struct World {
    declared: BTreeMap<RegistryName, Registry>,
    replaced: BTreeMap<RegistryName, Dir>,
    written: Option<Lock>,
    pins: Pins,
    /// The commit every revision of a repository names now.
    heads: BTreeMap<&'static str, &'static str>,
    /// The version tags of a repository and their commits, oldest first.
    tags: BTreeMap<&'static str, Vec<(&'static str, &'static str)>>,
    /// Whether each commit has a checkout before the walk.
    checked_out: bool,
    /// The manifest of each registry; any other directory holds one without imports.
    manifests: BTreeMap<&'static str, Manifest>,
}

impl World {
    fn new<const N: usize>(declared: [(&str, Registry); N]) -> Self {
        Self {
            declared: named(declared),
            replaced: BTreeMap::new(),
            written: None,
            pins: Pins::Keep,
            heads: BTreeMap::new(),
            tags: BTreeMap::new(),
            checked_out: false,
            manifests: BTreeMap::new(),
        }
    }

    fn head(mut self, repository: &'static str, id: &'static str) -> Self {
        self.heads.insert(repository, id);
        self
    }

    fn tagged<const N: usize>(
        mut self,
        repository: &'static str,
        tags: [(&'static str, &'static str); N],
    ) -> Self {
        self.tags.insert(repository, tags.to_vec());
        self
    }

    fn declaring(mut self, name: &str, registry: Registry) -> Self {
        self.declared.insert(name.into(), registry);
        self
    }

    fn importing<const N: usize>(
        mut self,
        dir: &'static str,
        registries: [(&str, Registry); N],
    ) -> Self {
        let manifest = Manifest {
            registries: named(registries),
            ..Manifest::default()
        };
        self.manifests.insert(dir, manifest);
        self
    }

    fn written(mut self, lock: Lock) -> Self {
        self.written = Some(lock);
        self
    }

    fn pins(mut self, pins: Pins) -> Self {
        self.pins = pins;
        self
    }

    fn checkout(commit: &Commit) -> Dir {
        dir(&format!("/store/{}", &commit.as_str()[..1]))
    }

    /// Walks to the end, and lists what the walk asked for on the way.
    fn walk(self) -> (Vec<String>, Result<Resolved, WalkError>) {
        let mut asked = Vec::new();
        let outcome = self.answer(&mut asked);
        (asked, outcome)
    }

    fn answer(self, asked: &mut Vec<String>) -> Result<Resolved, WalkError> {
        let mut step = Roots::new(self.declared, self.replaced)?.walk(Project {
            root: dir("/work"),
            core: dir("/core"),
            running: "0.4.0".parse().unwrap(),
            written: self.written,
            pins: self.pins,
        })?;
        loop {
            assert!(asked.len() < 100, "the walk does not end: {asked:?}");
            step = match step {
                Step::Resolve { key, source, next } => {
                    asked.push(format!("resolve {key}"));
                    let repository = source.url.repository();
                    let tagged = match (&source.revision, self.tags.get(repository)) {
                        (Revision::Version(range), Some(tags)) => {
                            let Some((_, id)) = tags.iter().rfind(|(tag, _)| range.allows(tag))
                            else {
                                return Err(next.unmatched().unwrap());
                            };
                            Some(*id)
                        }
                        _ => None,
                    };
                    let id = tagged.unwrap_or_else(|| self.heads[repository]);
                    next.resolved(at(source.revision, id))
                }
                Step::CheckOut {
                    key, commit, next, ..
                } => {
                    asked.push(format!("check out {key} {}", commit.short()));
                    next.checked_out(Self::checkout(&commit))?
                }
                Step::LookUp { commit, next } => {
                    asked.push(format!("look up {}", commit.short()));
                    let checkout = Self::checkout(&commit);
                    next.looked_up(self.checked_out.then_some(checkout))?
                }
                Step::Read { dir, next, .. } => {
                    asked.push(format!("read {dir}"));
                    let place = dir.to_string();
                    next.read(Contents {
                        manifest: self
                            .manifests
                            .get(place.as_str())
                            .cloned()
                            .unwrap_or_default(),
                        has_index: true,
                    })?
                }
                Step::Done { graph, lock } => return Ok(Resolved { graph, lock }),
            };
        }
    }
}

fn dirs(resolved: &Resolved) -> Vec<(String, String)> {
    resolved
        .graph
        .iter()
        .map(|(key, found)| (key.to_string(), found.dir.to_string()))
        .collect()
}

fn imports(resolved: &Resolved) -> Vec<(String, String, String)> {
    resolved
        .graph
        .imports()
        .filter(|import| import.name.as_str() != "gens")
        .map(|import| {
            (
                import.from.to_string(),
                import.name.to_string(),
                import.to.to_string(),
            )
        })
        .collect()
}

fn triples<const N: usize>(expected: [(&str, &str, &str); N]) -> Vec<(String, String, String)> {
    expected
        .map(|(from, name, to)| (from.to_owned(), name.to_owned(), to.to_owned()))
        .to_vec()
}

#[test]
fn every_declared_registry_is_fetched_before_the_first_is_read() {
    let (asked, resolved) = World::new([("a", git("a")), ("b", path("../b")), ("c", git("c"))])
        .head("a", OLD)
        .head("c", NEW)
        .walk();
    assert_eq!(
        asked,
        [
            "resolve a",
            "check out a 0000000",
            "resolve c",
            "check out c 1111111",
            "read /store/0",
            "read /b",
            "read /store/1",
            "read /core",
        ]
    );
    let lock = pinned([("a", git("a"), OLD), ("c", git("c"), NEW)]);
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock));
}

#[test]
fn a_source_two_registries_import_is_fetched_once() {
    let (asked, resolved) = World::new([("a", path("../a")), ("b", path("../b"))])
        .importing("/a", [("shared", git("shared"))])
        .importing("/b", [("common", git("shared"))])
        .head("shared", OLD)
        .walk();
    assert_eq!(
        asked,
        [
            "read /a",
            "resolve a/shared",
            "check out a/shared 0000000",
            "read /b",
            "read /core",
            "read /store/0",
        ]
    );
    assert_eq!(
        imports(&resolved.unwrap()),
        triples([("/a", "shared", "/store/0"), ("/b", "common", "/store/0"),])
    );
}

#[test]
fn a_source_at_two_revisions_is_a_conflict() {
    let (_, resolved) = World::new([("a", path("../a")), ("b", path("../b"))])
        .importing("/a", [("shared", git("shared"))])
        .importing("/b", [("shared", branch("shared", "next"))])
        .head("shared", OLD)
        .walk();
    assert_eq!(
        resolved.unwrap_err().to_string(),
        "registries a/shared and b/shared are one source at different revisions, \
         the default branch and branch next"
    );
}

#[test]
fn a_directory_written_two_ways_is_one_source() {
    let at = |inside: &str, name: &str| {
        Registry::Git(Source {
            dir: Some(inside.to_owned().try_into().unwrap()),
            ..source("bolts", Revision::Ref(Ref::Branch(name.to_owned())))
        })
    };
    for spelled in ["in/two", "in//two", "in/./two", "in/two/"] {
        let (_, resolved) = World::new([("a", path("../a")), ("b", path("../b"))])
            .importing("/a", [("bolts", at("in/two", "main"))])
            .importing("/b", [("bolts", at(spelled, "next"))])
            .head("bolts", OLD)
            .walk();
        assert_eq!(
            resolved.unwrap_err().to_string(),
            "registries a/bolts and b/bolts are one source at different revisions, \
             branch main and branch next",
            "{spelled}"
        );
    }
}

#[test]
fn two_directories_of_a_repository_are_two_sources() {
    let (_, resolved) = World::new([("a", path("../a"))])
        .importing(
            "/a",
            [("x", within("shared", "x")), ("y", within("shared", "y"))],
        )
        .head("shared", OLD)
        .walk();
    assert_eq!(
        imports(&resolved.unwrap()),
        triples([("/a", "x", "/store/0/x"), ("/a", "y", "/store/0/y")])
    );
}

#[test]
fn a_directory_imported_as_two_sources_serves_every_import() {
    let world = |other: &Registry| {
        World::new([
            ("a", path("../a")),
            ("b", path("../b")),
            ("c", path("../c")),
        ])
        .importing("/a", [("bolts", within("bolts", "in/two"))])
        .importing("/b", [("mid", path("../bmid"))])
        .importing("/c", [("mid", path("../cmid"))])
        .importing("/bmid", [("bolts", other.clone())])
        .importing("/cmid", [("bolts", other.clone())])
        .head("bolts", OLD)
    };
    for other in [
        within("bolts", "in/two"),
        within("bolts", "in//two"),
        within("bolts.git", "in/two"),
    ] {
        let (asked, resolved) = world(&other).walk();
        let resolved = resolved.unwrap();
        let bolts: Vec<_> = imports(&resolved)
            .into_iter()
            .filter(|(_, name, _)| name == "bolts")
            .collect();
        assert_eq!(
            bolts,
            triples([
                ("/a", "bolts", "/store/0/in/two"),
                ("/bmid", "bolts", "/store/0/in/two"),
                ("/cmid", "bolts", "/store/0/in/two"),
            ])
        );
        let reads = asked.iter().filter(|asked| asked.ends_with("in/two"));
        assert_eq!(reads.count(), 1, "{asked:?}");
    }
}

#[test]
fn a_declared_registry_serves_its_source_at_every_revision() {
    let (asked, resolved) = World::new([("a", path("../a")), ("shared", git("shared"))])
        .importing("/a", [("shared", branch("shared", "next"))])
        .head("shared", OLD)
        .walk();
    assert!(!asked.contains(&"resolve a/shared".to_owned()));
    assert_eq!(
        imports(&resolved.unwrap()),
        triples([("/a", "shared", "/store/0")])
    );
}

#[test]
fn a_path_in_a_repository_stays_in_it() {
    let world = |to: &str| {
        World::new([("a", within("a", "core"))])
            .importing("/store/0/core", [("base", path(to))])
            .head("a", OLD)
    };
    let (_, resolved) = world("../base").walk();
    let resolved = resolved.unwrap();
    assert_eq!(
        imports(&resolved),
        triples([("/store/0/core", "base", "/store/0/base")])
    );
    let base = resolved
        .graph
        .iter()
        .find(|(key, _)| key.as_str() == "a/base");
    assert_eq!(
        base.unwrap().1.resolved,
        Some(at(Revision::Ref(Ref::Default), OLD))
    );

    let (asked, refused) = world("../../base").walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a/base: `path` leaves the repository; a `git` registry names another"
    );
    assert_eq!(asked.last().unwrap(), "read /store/0/core");
}

#[test]
fn registries_importing_each_other_are_read_once() {
    let (asked, resolved) = World::new([("a", path("../a"))])
        .importing("/a", [("b", path("../b")), ("itself", path("."))])
        .importing("/b", [("a", path("../a"))])
        .walk();
    assert_eq!(asked, ["read /a", "read /core", "read /b"]);
    let resolved = resolved.unwrap();
    assert_eq!(
        dirs(&resolved),
        [("a", "/a"), ("a/b", "/b"), ("gens", "/core")]
            .map(|(key, dir)| (key.to_owned(), dir.to_owned()))
    );
    assert_eq!(
        imports(&resolved),
        triples([("/a", "b", "/b"), ("/a", "itself", "/a"), ("/b", "a", "/a"),])
    );
}

#[test]
fn a_pin_holds_until_its_declaration_changes() {
    let lock = pinned([("a", git("a"), OLD)]);
    let (asked, resolved) = World::new([("a", git("a"))])
        .written(lock.clone())
        .head("a", NEW)
        .walk();
    assert_eq!(asked[0], "check out a 0000000");
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock.clone()));

    let (asked, resolved) = World::new([("a", branch("a", "next"))])
        .written(lock)
        .head("a", NEW)
        .walk();
    assert_eq!(asked[0], "resolve a");
    let moved = pinned([("a", branch("a", "next"), NEW)]);
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(moved));
}

#[test]
fn a_range_keeps_its_pin_until_it_refuses_the_tag() {
    let world = |range| {
        World::new([("a", version("a", range))])
            .written(pinned([("a", version("a", "0.2"), OLD)]))
            .head("a", NEW)
    };
    for (range, asked_first, id) in [
        ("0.2", "check out a 0000000", OLD),
        (">=0.2, <0.4", "check out a 0000000", OLD),
        ("0.3", "resolve a", NEW),
    ] {
        let (asked, resolved) = world(range).walk();
        assert_eq!(asked[0], asked_first, "{range}");
        let lock = pinned([("a", version("a", range), id)]);
        assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock), "{range}");
    }
}

#[test]
fn a_range_in_place_of_a_ref_is_resolved_afresh() {
    for (before, after) in [
        (git("a"), version("a", "0.3")),
        (version("a", "0.2"), branch("a", "next")),
    ] {
        let (asked, resolved) = World::new([("a", after.clone())])
            .written(pinned([("a", before, OLD)]))
            .head("a", NEW)
            .walk();
        assert_eq!(asked[0], "resolve a");
        let lock = pinned([("a", after, NEW)]);
        assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock));
    }
}

#[test]
fn an_update_moves_a_range_to_its_newest_tag() {
    let declared = || version("a", ">=0.2, <0.4");
    let before = pinned([("a", declared(), OLD)]);
    let (asked, resolved) = World::new([("a", declared())])
        .written(before.clone())
        .pins(Pins::Move(Scope::Every))
        .head("a", NEW)
        .walk();
    assert_eq!(asked[0], "resolve a");
    let resolved = resolved.unwrap();
    let moved: Vec<_> = resolved.graph.moved(&before, &Scope::Every);
    let [moved] = moved.as_slice() else {
        panic!("one registry moved: {moved:?}");
    };
    assert_eq!(moved.to_string(), "a: 0000000 (v0.2.0) → 1111111 (v0.3.0)");
    let lock = pinned([("a", declared(), NEW)]);
    assert_eq!(resolved.lock, LockChange::Replace(lock));
}

#[test]
fn a_pin_that_may_not_move_holds_for_a_range_allowing_its_tag() {
    for pins in [Pins::Locked, Pins::Offline] {
        let world = |range| World {
            checked_out: true,
            pins: pins.clone(),
            written: Some(pinned([("a", version("a", "0.2"), OLD)])),
            ..World::new([("a", version("a", range))])
        };
        let (_, resolved) = world(">=0.2, <0.4").walk();
        assert_eq!(resolved.unwrap().lock, LockChange::Keep);

        let (asked, refused) = world("0.3").walk();
        assert_eq!(
            refused.unwrap_err().to_string(),
            "registry a is not pinned in gens.lock; a sync pins it"
        );
        assert_eq!(asked, NOTHING);
    }
}

/// Registries `a`, `b` and so on, importing one source in a range each.
fn sharing<const N: usize>(ranges: [(&'static str, &str); N]) -> World {
    let declared = ranges.map(|(name, _)| (name, path(&format!("../{name}"))));
    let world = World::new(declared).tagged("shared", [("v0.2.0", OLD), ("v0.3.0", NEW)]);
    ranges.into_iter().fold(world, |world, (name, range)| {
        let importing = match name {
            "a" => "/a",
            "b" => "/b",
            _ => "/c",
        };
        world.importing(importing, [("shared", version("shared", range))])
    })
}

#[test]
fn registries_share_the_newest_version_in_their_ranges() {
    let (asked, resolved) = sharing([("a", ">=0.2, <0.4"), ("b", "0.2")]).walk();
    assert_eq!(
        asked,
        [
            "read /a",
            "resolve a/shared",
            "check out a/shared 1111111",
            "read /b",
            "read /a",
            "resolve a/shared",
            "check out a/shared 0000000",
            "read /b",
            "read /core",
            "read /store/0",
        ]
    );
    let resolved = resolved.unwrap();
    assert_eq!(
        imports(&resolved),
        triples([("/a", "shared", "/store/0"), ("/b", "shared", "/store/0")])
    );
    let lock = pinned([("a/shared", version("shared", ">=0.2, <0.4"), OLD)]);
    assert_eq!(resolved.lock, LockChange::Replace(lock));

    for ranges in [
        [("a", "0.2"), ("b", ">=0.2, <0.4")],
        [("a", "0.2"), ("b", "*")],
    ] {
        let (asked, resolved) = sharing(ranges).walk();
        assert_eq!(asked.iter().filter(|step| *step == "read /a").count(), 1);
        let lock = pinned([("a/shared", version("shared", "0.2"), OLD)]);
        assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock));
    }
}

#[test]
fn a_range_found_late_narrows_those_found_before() {
    let (_, resolved) = sharing([("a", "*"), ("b", ">=0.2, <0.4"), ("c", "<0.3")]).walk();
    let lock = pinned([("a/shared", version("shared", "*"), OLD)]);
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock));
}

#[test]
fn ranges_sharing_no_version_are_a_conflict() {
    let refused = |world: World| world.walk().1.unwrap_err().to_string();
    assert_eq!(
        refused(sharing([("a", "0.2"), ("b", "0.3")])),
        "registries a/shared (version 0.2) and b/shared (version 0.3) import one source, and \
         none of its versions fits them all"
    );
    assert_eq!(
        refused(sharing([
            ("a", ">=0.2"),
            ("b", ">=0.2, <0.3"),
            ("c", "0.3")
        ])),
        "registries a/shared (version >=0.2) and b/shared (version >=0.2, <0.3) and c/shared \
         (version 0.3) import one source, and none of its versions fits them all"
    );
}

#[test]
fn a_range_and_a_branch_are_two_revisions() {
    let (_, refused) = sharing([("a", "0.2")])
        .declaring("b", path("../b"))
        .importing("/b", [("shared", branch("shared", "next"))])
        .walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registries a/shared and b/shared are one source at different revisions, \
         version 0.2 and branch next"
    );
}

#[test]
fn a_pin_holds_while_it_is_in_every_range() {
    let ranges = [("a", ">=0.2, <0.4"), ("b", "0.2")];
    let at = |id| pinned([("a/shared", version("shared", ">=0.2, <0.4"), id)]);
    let unresolved = |asked: &[String]| !asked.iter().any(|step| step.starts_with("resolve"));

    for pins in [Pins::Keep, Pins::Locked] {
        let (asked, resolved) = sharing(ranges).written(at(OLD)).pins(pins).walk();
        assert!(unresolved(&asked), "{asked:?}");
        resolved.unwrap();
    }

    let (_, resolved) = sharing(ranges).written(at(NEW)).walk();
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(at(OLD)));

    let locked = sharing(ranges).written(at(NEW)).pins(Pins::Locked);
    let (asked, refused) = locked.walk();
    assert!(unresolved(&asked), "{asked:?}");
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a/shared is not pinned in gens.lock; a sync pins it"
    );
}

#[test]
fn a_walk_starting_over_resolves_no_revision_twice() {
    let (mut asked, resolved) = sharing([("a", ">=0.2, <0.4"), ("b", "0.2")])
        .declaring("other", git("other"))
        .head("other", NEW)
        .pins(Pins::Move(Scope::Every))
        .walk();
    resolved.unwrap();
    asked.retain(|step| step.starts_with("resolve"));
    assert_eq!(
        asked,
        ["resolve other", "resolve a/shared", "resolve a/shared"]
    );
}

#[test]
fn an_update_moves_the_pins_it_names_and_those_they_lead_to() {
    let lock = pinned([
        ("a", git("a"), OLD),
        ("a/base", git("base"), OLD),
        ("b", git("b"), OLD),
    ]);
    let (asked, resolved) = World::new([("a", git("a")), ("b", git("b"))])
        .written(lock)
        .pins(Pins::Move(Scope::Named(["a".into()].into())))
        .importing("/store/1", [("base", git("base"))])
        .head("a", NEW)
        .head("base", NEW)
        .walk();
    assert_eq!(
        asked,
        [
            "resolve a",
            "check out a 1111111",
            "check out b 0000000",
            "read /store/1",
            "resolve a/base",
            "check out a/base 1111111",
            "read /store/0",
            "read /core",
        ]
    );
    let moved = pinned([
        ("a", git("a"), NEW),
        ("a/base", git("base"), NEW),
        ("b", git("b"), OLD),
    ]);
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(moved));
}

#[test]
fn locked_pins_are_fetched_but_never_resolved() {
    let world = |lock| {
        World::new([("a", git("a"))])
            .pins(Pins::Locked)
            .written(lock)
    };
    let (asked, resolved) = world(pinned([("a", git("a"), OLD)])).walk();
    assert_eq!(asked[0], "check out a 0000000");
    assert_eq!(resolved.unwrap().lock, LockChange::Keep);

    let (asked, refused) = world(pinned([("a", branch("a", "next"), OLD)])).walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a is not pinned in gens.lock; a sync pins it"
    );
    assert_eq!(asked, NOTHING);
}

#[test]
fn offline_a_registry_is_only_looked_up() {
    let world = |checked_out, lock| World {
        checked_out,
        pins: Pins::Offline,
        written: lock,
        ..World::new([("a", git("a"))])
    };
    let lock = pinned([("a", git("a"), OLD)]);

    let (asked, resolved) = world(true, Some(lock.clone())).walk();
    assert_eq!(asked, ["look up 0000000", "read /store/0", "read /core"]);
    assert_eq!(resolved.unwrap().lock, LockChange::Keep);

    let (_, refused) = world(false, Some(lock)).walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a: 0000000 is not fetched yet; a sync fetches it"
    );

    let (asked, refused) = world(true, None).walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a is not pinned in gens.lock; a sync pins it"
    );
    assert_eq!(asked, NOTHING);
}

#[test]
fn a_directory_in_place_of_a_registry_keeps_its_pin() {
    let lock = pinned([("a", git("a"), OLD)]);
    let (asked, resolved) = World {
        replaced: [("a".into(), dir("/mine"))].into(),
        written: Some(lock.clone()),
        ..World::new([("a", git("a"))])
    }
    .walk();
    assert_eq!(asked, ["read /mine", "read /core"]);
    assert_eq!(resolved.unwrap().lock, LockChange::Replace(lock));

    let (_, refused) = World {
        replaced: [("b".into(), dir("/mine"))].into(),
        ..World::new([("a", git("a"))])
    }
    .walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "--registry b: gens.ncl declares no registry b"
    );
}

#[test]
fn the_lock_file_goes_with_the_last_git_registry() {
    let world = || World::new([("a", path("../a"))]);
    let (_, resolved) = world().written(pinned([("a", git("a"), OLD)])).walk();
    assert_eq!(resolved.unwrap().lock, LockChange::Remove);

    let (_, resolved) = world().walk();
    assert_eq!(resolved.unwrap().lock, LockChange::Keep);
}

#[test]
fn a_name_gens_provides_is_no_registry() {
    let (_, refused) = World::new([("host", path("../host"))]).walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "gens.ncl's registry host: `host` is a package gens writes for each project; \
         name the registry otherwise"
    );
    let (_, refused) = World::new([("a", path("../a"))])
        .importing("/a", [("files", path("../files"))])
        .walk();
    assert_eq!(
        refused.unwrap_err().to_string(),
        "registry a: `files` is a package gens writes for each project; \
         name the registry otherwise"
    );
    let (_, refused) = World::new([("a", path("../a"))])
        .importing("/a", [("gens", path("../gens"))])
        .walk();
    assert!(matches!(refused, Err(WalkError::ImportsCore(key)) if key.as_str() == "a"));
}

#[test]
fn a_project_may_declare_the_core_library_itself() {
    let (asked, resolved) = World::new([("gens", path("../gens"))]).walk();
    assert_eq!(asked, ["read /gens"]);
    assert_eq!(resolved.unwrap().graph.core(), &dir("/gens"));
}

#[test]
fn every_registry_but_the_core_library_imports_it() {
    let (_, resolved) = World::new([("a", path("../a"))]).walk();
    let resolved = resolved.unwrap();
    let imports: Vec<_> = resolved.graph.imports().collect();
    let [import] = imports.as_slice() else {
        panic!("one registry imports the core library: {imports:?}");
    };
    assert_eq!(import.from, &dir("/a"));
    assert_eq!(import.name.as_str(), "gens");
    assert_eq!(import.to, &dir("/core"));
}

#[test]
fn a_registry_names_the_gens_it_needs() {
    let needing = |version: &str| {
        let mut world = World::new([("a", path("../a"))]);
        let manifest = Manifest {
            gens: Oldest::read(version),
            ..Manifest::default()
        };
        world.manifests.insert("/a", manifest);
        world.walk().1
    };
    assert!(needing("0.4").is_ok());
    assert_eq!(
        needing("0.5").unwrap_err().to_string(),
        "registry a needs gens >= 0.5, and this is gens 0.4.0; \
         install it, e.g. mise use -g github:srnnkls/gens@0.5"
    );
    assert_eq!(
        needing(" soon ").unwrap_err().to_string(),
        "registry a: `gens = \"soon\"` is not a version, as in \"0.3.0\""
    );
}
