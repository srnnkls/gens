# Stock nls on gens files, beside gens lsp

Status: Decided 2026-12-12: D1–D7 as recommended. Revised 2026-12-12: answers carry resolved paths only, and Nickel's own package resolution is the built-in driver (D1, D4, D8). Proposed 2026-12-13: drivers registered per machine by marker file, the answer one package map, gens's project data packages, the command `gens resolve`, markers in one directory answered together (D2, D9–D12). Revised 2026-12-13: who reports which errors on `gens.ncl` (D5, `docs/diagnostics-boundary-study.md`).

## Summary

Stock nls, the Nickel language server, cannot load gens files today. It fills no package map, so `import loqui` and `import gens` fail. It cannot see the registry index gens generates in place of a missing `main.ncl`. And it cannot read the per-project `nickelfs://gens/files.ncl`, `glob.ncl` and `host.ncl` the core imports.

The design makes the interface between nls and any package resolver a resolved package map: the `PackageMap` type Nickel's core already has, which Nickel's package manager builds from `Nickel-pkg.ncl` and gens builds from `gens.lock`.

- nls takes a resolved package map per project root from a package driver, as gopls does:
  - Nickel's own manifest resolution, the built-in driver for `Nickel-pkg.ncl`;
  - a command registered on the machine for a marker file, as gens registers `gens resolve` for `gens.ncl`.
- A file belongs to the nearest directory holding a marker. Drivers whose markers share that directory answer together.
- gens answers with the map it builds for its own evaluation and the files whose change makes the answer stale. Its project data, once virtual files, are packages of its core, so the map is the whole resolution.
- nls keeps one analysis world per project, and routes a file outside every project to the world that imported it.
- gens writes every file it generates to disk: registry indexes into its store checkouts, per-project data into its cache. Definitions land in real files.
- nls keeps the parse and type errors of `gens.ncl` and of every open file; gens lsp reports every other error its evaluation hits (`docs/diagnostics-boundary-study.md`).

Nothing in nls names gens, and Nickel packages work through the same path. Projects gain no file, nls runs only commands the machine registered, and gens's import resolution stays in one place.

## Question

How does stock nls give `gens.ncl` and the registry files it imports completion, hover, definition and correct diagnostics, while `gens lsp` serves only gens's own features beside it: lineage hover, definitions into sources, gens errors, meros data? The same mechanism has to serve Nickel's own packages when nls supports them.

Goals: L1 nls works on gens files; L2 gens lsp stays an add-on, no feature answered twice; L3 nothing in nls or core names gens; L4 no machine state in the repository, and no new file in it; L5 one place encodes gens's import resolution; G7 (`docs/study.md`) rules an author must know; G8 (`docs/study.md`) no manual step after an update.

## Prior art

- rust-analyzer's `workspace.discoverConfig` runs a configured command with a path, reads a project description from its output and re-runs it on `filesToWatch`.
- gopls resolves packages through a driver: `go list` by default, or an external one named by `GOPACKAGESDRIVER` or found on PATH as `gopackagesdriver`, with a `NotHandled` answer that falls back to the default. The description holds paths, not file contents, and the repository names no driver.
- hie-bios picks a project's cradle from marker files (`cabal.project`, `stack.yaml`) when no `hie.yaml` names one.
- Build Server Protocol connection files may be committed "if and only if they do not contain machine-dependent information like absolute paths"; globally installed tools register in user or system data directories instead.
- clangd runs no compiler named in project data unless a user flag allows it: "we're executing otherwise unknown binaries!"
- pkl-lsp serves an external reader's content under a URI naming the project that declared it. It keeps every project of the workspace in one map keyed by project.
- gopls keeps one view per module, picks a file's view from the nearest `go.mod` or `go.work`, and writes nothing into its shared module cache.
- Known failures:
  - descriptors with absolute paths written to disk broke users (rust-analyzer#14402, #14735);
  - stale generated state needed manual cleanups (vscode-go#2715);
  - a file shared by two projects got two or borrowed analyses (rust-analyzer#19874, clangd#1516);
  - a jump into an embedded source with no file on disk lands nowhere (nickel#1557).
- Nickel's package support resolves `Nickel-pkg.ncl` and its lock into a `PackageMap` (`Resolution::package_map`). Releases ship it disabled; nls has none, and nobody upstream works on it.
- `nickelfs://` virtual files came from upstream (#2685), for embedders that "embed include files inside my app … as though they existed on disk". Its maintainer suggested preloading in-memory content as packages, and resists new import syntax.

## Where gens stands

- `registry::load` builds gens's evaluation setup through core's `SourceCache` API:
  - the package map from the resolved graph (`graph.package_map()`: a top-level table and a table keyed by package directory and name);
  - an in-memory `main.ncl` for each registry whose manifest names its packages;
  - the virtual files `files.ncl` and `glob.ncl`, the texts of project files gens reads;
  - `host.ncl`, a failing stub outside `gens init`.
- Registry checkouts live in the store, `<cache>/gens/sources/<commit>`, read-only, shared by every project, and each holds the registry's own `gens.ncl`.
- With that setup preloaded, nls passed on gens's own `gens.ncl`:
  - completion after `loqui.` listed the packages;
  - definition jumped into the store;
  - there were no diagnostics.

  A store file opened after a jump kept the package it got when imported. Hover answered `Dyn`, since the values carry no static types.
- One nls `SourceCache` holds one package map and one top-level table, and keys virtual files by name. Two gens projects in one nls collide.
- nls's background evaluator is a subprocess that rebuilds its world from file texts with default settings.

## Design

### The answer

A driver answers for the directory holding its marker, the project's root, with resolved paths only:

```json
{
  "packages": {
    "top_level": {
      "loqui": "/…/sources/613f…",
      "gens": "/…/sources/4ee1…/core",
      "files": "/…/gens/projects/<root digest>/files"
    },
    "packages": [
      { "parent": "/…/sources/613f…", "name": "gens", "path": "/…/sources/4ee1…/core" },
      { "parent": "/…/sources/4ee1…/core", "name": "files", "path": "/…/gens/projects/<root digest>/files" }
    ]
  },
  "watch": ["gens.ncl", "gens.lock", "…"],
  "evaluate": false
}
```

`packages` serializes core's `PackageMap`, the interface Nickel's package RFC names for outside resolvers. A command may answer `NotHandled` instead. On an error it can place in the project, a driver still answers, with `watch` and no packages, so the next change re-asks.

### nls (fork of `nickel-lang/nickel`, offered upstream)

1. Drivers. A driver registers in nls's user data directory, one file per driver: `drivers/<name>.json` holding `{ "marker": "gens.ncl", "command": ["/…/bin/gens", "resolve"] }`. nls creates the directory at startup. Nickel's manifest resolution is the built-in driver for `Nickel-pkg.ncl`.
2. Discovery. For a file, nls walks up to the nearest directory holding a registered marker, stopping at a repository's top (`.git`), before it looks at known roots. It runs the driver of every marker there with the file's path, in that directory: registered drivers in file-name order, the built-in driver last. A driver runs with a timeout.
3. Markers in one directory. nls unions the answers. A top-level name two drivers define goes to the earlier one, and nls logs the conflict; so does a package key two drivers map differently. `NotHandled` and a failing driver drop out of the union. `evaluate` is false if any driver says so.
4. One world per project. nls keeps a world per root with that root's package map. A file goes to the world of its nearest root. A file outside every root goes to the world whose imports reached it, else to the default world.
5. Watching. nls watches the answers' `watch` files, the built-in driver's `Nickel-pkg.ncl` and lock, and the drivers directory. On a change to an answer's files it asks again and rebuilds that world; on a change to the drivers directory it asks again for every root and every file without a project.
6. A file that gains a package it lacked, through a later import, drops its analysis.
7. `evaluate = false` skips background evaluation for files under the root.

### gens

1. Project data as packages. gens's core imports `files`, `glob` and `host` as packages instead of `nickelfs://` virtual files. The map gives them directories under `<cache>/gens/projects/<root digest>/`, keyed by the core's directory and listed under `top_level`; the three names are reserved, as `gens` is. gens's evaluation and its answer take them from one function.
2. `gens resolve FILE`, hidden from `gens --help`, resolves a file's imports to package roots for the nearest `gens.ncl`:
   - `packages`: the map gens evaluates with;
   - `evaluate = false`;
   - `watch`: `gens.ncl`, `gens.lock`, the gens binary, each path registry's manifest and Nickel sources, and the files the `files` and `glob` packages read.

   It answers `NotHandled` for a path inside gens's store. It never fetches. A project it cannot resolve now, as one whose checkouts the store lacks, whose `gens.ncl` does not parse, without `gens.lock`, or pinning a core of an older gens, answers without packages, prints the error, and watches the checkouts `gens.lock` pins, so the next `gens sync` re-applies.
3. Registry indexes on disk. When gens resolves a registry whose manifest names its packages, it writes the index as `main.ncl`:
   - for a store registry, into the checkout;
   - for a path registry, into `<cache>/gens/projects/<root>/<registry>/`, the directory the map gives that registry.

   gens writes through a temporary file and a rename, when the file is missing or differs, and evaluates the written file like any other. A manifest that names packages while its registry ships a `main.ncl` is an error.
4. `gens lsp` publishes every error its evaluation hits except the parse and type errors of `gens.ncl` itself and of open files, which nls reports (`docs/diagnostics-boundary-study.md`). On `.ncl` files it answers hover with the output units a value writes, and leaves definition and completion to nls.
5. `gens sync`, `gens init` and `gens lsp` write gens's registration into nls's drivers directory, computed as nls computes it, when it is missing or differs; `sync --check` does not, and a failed write is a warning. The command is the absolute path of `gens` as the writer's PATH finds it, so an editor's PATH does not matter and a version manager's shim keeps choosing the version per project. A machine that bootstraps a project with a sync has it.

## Gains

- nls on gens files: completion, definition, and diagnostics without false errors. Hover shows Nickel's view, and gens's lineage beside it.
- One interface for every resolver: Nickel's package manager is the built-in driver, gens a registered one, and any tool that resolves Nickel imports itself, as organist, answers the same way.
- Import resolution in one place: the function that sets up gens's evaluation also answers nls.
- Every file a definition reaches exists on disk, generated files included.
- No file in the project, and no command chosen by a repository: nls runs what the machine registered.
- No manual step after `gens update`, a gens upgrade or an edit to a file gens reads: watched files re-apply.
- The answer can feed the CLI too, so `nickel export gens.ncl` resolves like gens.

## Costs

- Five nls changes: drivers with marker discovery and the union, per-project worlds, watching, analysis drop and per-root evaluation. The per-project worlds are the largest. Core needs none. The built-in driver brings `nickel-lang-package`, and with it `gix`, into nls, and needs an offline resolution from the lock that the package crate lacks. Upstream acceptance is unknown.
- gens writes into its store checkouts, which until now held fetched content only, and keeps a per-project directory in its cache.
- gens writes into nls's user data directory. A machine without the registration sees gens files as plain Nickel, with failing imports.
- nls runs `gens resolve` for every `gens.ncl` it opens, in any clone. It never fetches, and it reads the repository as `gens sync` would, without applying outputs.
- `evaluate = false` also stops background evaluation of other `.ncl` files under the root, including a Nickel project's own files beside `gens.ncl`.
- Beside `Nickel-pkg.ncl`, `gens.ncl` may import a Nickel dependency nls resolves and gens's evaluation does not; the import error arises loading `gens.ncl`, which gens leaves to nls, so no server reports it.

## Positioning

The design is gopls's driver model applied to Nickel: Nickel's package manager is the built-in driver, a command registered for a marker file an external one, as gopls's driver comes from the environment and hie-bios picks cradles by marker, and both answer with core's `PackageMap`. gens's project data become packages in the same map, so the protocol carries no file contents and no second map. Upstream already accepted the virtual files, and its maintainer floated preloading content.

## Decisions

| # | Decision | Goals | Recommendation | Rejected |
|---|---|---|---|---|
| D1 | How nls learns a gens project | L1, L3, L5, G8 | A driver answering with resolved paths: core's `PackageMap` | Lowering gens into Nickel packages: a second resolution model to keep equal, `Nickel-pkg.ncl` and `Nickel-pkg.lock` at the root, package metadata invented for wrappers, staleness between syncs. Sending file contents: a second channel for what files on disk carry, and definitions into contents open nothing |
| D2 | Where the command is named | G7, L4 | A per-machine registration in nls's user data directory, keyed by a marker file name, written by `gens sync` | A committed `Nls-project.ncl`: a file in every project, and nls running a command the repository chose. An editor setting: nls stays broken in every editor without it, and the nickel VS Code extension sends no settings. A fixed driver name on PATH: runs for every Nickel file |
| D3 | Several projects in one nls | L1 | One world per project; files outside every project go to the world that imported them | One project per nls instance: a server cannot refuse a file, and the editor routes before nls runs |
| D4 | Generated files | L1, L5 | On disk: indexes into store checkouts or, for path registries, the project's cache directory; project data packages into the project's cache directory; gens evaluates the same files | In memory: definitions open a missing file, and an empty buffer an editor opens replaces the source |
| D5 | Diagnostics and hover on `gens.ncl` | L2 | nls: parse and type errors of `gens.ncl` and open files, definition, completion, Nickel hover. gens lsp: every other error, lineage hover. Background evaluation off for the root, as gens's evaluation of `gens.ncl` differs from a plain one (`docs/diagnostics-boundary-study.md`) | Both servers publishing every error |
| D6 | Keeping nls current | G8 | nls watching the answer's files and the drivers directory, re-asking and rebuilding the world | Restarting nls by hand |
| D7 | Network from the language server | L1 | Never: a missing checkout is left out of the answer and watched until `gens sync` fetches it | Fetching during `didOpen` |
| D8 | Nickel's own packages | L1, L3 | Nickel's manifest resolution as nls's built-in driver, answering with the same `PackageMap` | A gens-only path in nls: Nickel packages would need their own mechanism later |
| D9 | Handoff | G8, L3, L4 | nls runs the registered command and watches what it answers | A generated map file nls reads: stale after `git switch` or a pull without gens running, missing in fresh clones and worktrees, and found across checkout boundaries |
| D10 | gens's project data | L3, L5 | Packages of gens's core, in the one package map | Virtual files mapped to paths: a second map in the answer and a core change in the fork |
| D11 | The command's name | G7 | `gens resolve FILE`, a verb like gens's others: it resolves a file's imports to package roots, offline; gens's verbs that fetch and lock are `sync` and `update` | `gens nickel`, after its consumer; `gens imports`, which says nothing of what it does; `gens package-driver`, a role, not a verb; `gens package-map`, which collides with gens's own packages |
| D12 | `gens.ncl` beside `Nickel-pkg.ncl` | L1, L3 | Both drivers answer; nls unions the maps, the registered driver winning a shared top-level name | gens resolving Nickel packages itself: gens becomes a Nickel package client. One driver per directory: the project's own files or `gens.ncl` lose their imports |

## Open questions

- A store file opened directly, without being imported in the session, belongs to no project and reports its `import gens` as failing.
- Unsaved edits to `gens.ncl` reach nls's project only on save.
- A new file matching a glob a package reads makes no project stale; watching a `**/` pattern means watching the root.
- Nickel's built-in driver has no offline mode: `ManifestFile::lock` writes the lock and may download. nls's background evaluation receives no package map, so manifest projects that evaluate report `NoPackageMap`.
- In editors that start one server per root, as lsp-mode, a store file a jump opens may start a fresh instance that knows no project. Whether the nickel client declares itself multi-root, so one instance receives store files, is per editor.
- How the CLI takes an answer: the same registrations, or a flag naming a written answer.
- Upstream's open workspace RFC (#2746, `Nickel-wrk.ncl`) says nothing about nls; it is where registered drivers could be proposed.
- Upstream: whether the maintainers take the drivers, the per-project worlds and the watching, or the fork carries them.
- Where nls's user data directory is on each platform, and whether upstream prefers registrations in Nickel or JSON.
- gens's store under a known root, for registries without a `gens.ncl` of their own.
- Beside `Nickel-pkg.ncl`, gens's top-level names resolve in nls where the `nickel` CLI rejects them.

## Sources

- rust-analyzer: `workspace.discoverConfig` documentation; issues #8521, #14402, #14735, #19874, #20622, #22903.
- hie-bios `hie.yaml` cradles; Build Server Protocol connection files; clangd `--query-driver`; Bloop configuration files; lspkl #23, #25.
- gopls: `GOPACKAGESDRIVER` (`golang.org/x/tools/go/packages`); issues #45607, #57979; vscode-go#2715.
- pkl-lsp source: project resolution and `pkl-lsp:` URIs; issues #91, #134.
- clangd#1516; hedron `compile_commands.json` extractor; rules_rust rust-analyzer integration.
- Nickel: manual, package management; RFC 006, RFC 010 (#2746); PRs #1795, #1983, #2383, #2685, #2738; issues #329, #1557, #1585, #1643, #2180, #2217, #2322, #2356, #2362, #2745.
- nickel source at the gens pin: `lsp/nls/src/{world.rs,background.rs,files.rs,contracts.rs}`, `core/src/cache.rs`, `core/src/package.rs`, `package/src/{manifest.rs,lock.rs,snapshot.rs,resolve.rs}`, `cli/src/{input.rs,package.rs}`.
- gens source: `src/registry.rs`, `src/graph.rs`, `src/files.rs`, `src/host.rs`, `src/fetch.rs`, `core/main.ncl`.
