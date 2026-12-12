# Stock nls on gens files, beside gens lsp

Status: Decided 2026-12-12: D1–D7 as recommended.

## Summary

Stock nls, the Nickel language server, cannot load gens files today. It fills no package map, so `import loqui` and `import gens` fail. It cannot see the registry index gens generates in place of a missing `main.ncl`. And it cannot read the per-project `nickelfs://gens/files.ncl`, `glob.ncl` and `host.ncl` the core imports.

The proposed design makes the protocol between nls and gens the source setup Nickel's core already exposes to embedders: a package map, sources at paths, and virtual files by name.

- nls asks a command, named in a committed configuration file it finds upward, for a file's project.
- gens answers with the setup it builds for its own evaluation, plus the files whose change makes the answer stale.
- nls keeps one analysis world per project, and routes a file outside every project to the world that imported it.
- gens writes each registry's index into its store checkout, so definitions land in real files.
- nls keeps parse and type errors; gens lsp keeps gens's own and evaluation errors.

Nothing in nls names gens. The repository gains one configuration file without machine paths, and gens's import resolution stays in one place.

## Question

How does stock nls give `gens.ncl` and the registry files it imports completion, hover, definition and correct diagnostics, while `gens lsp` serves only gens's own features beside it: lineage hover, definitions into sources, gens errors, meros data?

## Prior art

- rust-analyzer's `workspace.discoverConfig` runs a configured command with a path, reads a project description from its output and re-runs it on `filesToWatch`. gopls's `GOPACKAGESDRIVER` does the same through an environment variable, with a `NotHandled` answer for files the tool leaves to the default. Neither description carries file contents.
- pkl-lsp serves an external reader's content under a URI naming the project that declared it. It keeps every project of the workspace in one map keyed by project.
- gopls keeps one view per module, picks a file's view from the nearest `go.mod` or `go.work`, and writes nothing into its shared module cache.
- Known failures:
  - descriptors with absolute paths written to disk broke users (rust-analyzer#14402, #14735);
  - stale generated state needed manual cleanups (vscode-go#2715);
  - a file shared by two projects got two or borrowed analyses (rust-analyzer#19874, clangd#1516);
  - a jump into an embedded source that has no file on disk lands nowhere (nickel#1557).
- Nickel's package support writes `Nickel-pkg.lock` beside the manifest and wants a manifest with package metadata in every `'Path` dependency. Releases ship it disabled; nls has none, and nobody upstream works on it.
- `nickelfs://` virtual files came from upstream (#2685), for embedders that "embed include files inside my app … as though they existed on disk". Its maintainer suggested preloading in-memory content as packages, and resists new import syntax.

## Where gens stands

- `registry::load` builds gens's evaluation setup, all through core's `SourceCache` API:
  - the package map from the resolved graph;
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

### nls (fork of `nickel-lang/nickel`, offered upstream)

1. Project command. A configuration file nls finds upward, as it finds `Nls-contracts.ncl`, names a command. For a file outside every known project, nls runs it with the file's path. The answer is `NotHandled`, or `{ root, package_map, sources, virtual_files, watch, evaluate }`.
2. One world per project. nls keeps a world per root, with that root's package map, sources and virtual files. A file under a root goes to its world. A file outside every root goes to the world whose imports reached it, else to the default world.
3. Watching. nls registers the answer's `watch` globs with the client (`workspace/didChangeWatchedFiles`). On a change it re-runs the command and re-applies the answer, invalidating every file whose id the re-apply replaces and their importers.
4. A file that gains a package it lacked, through a later import, drops its analysis.
5. `evaluate = false` skips background evaluation for files under the root.
6. A `nickelfs://` import resolves through the world's virtual files.

### gens

1. `gens nickel <file>` prints the project of the nearest `gens.ncl`: the setup `registry::load` builds, from one shared function, with `evaluate = false`. It prints `NotHandled` for a path inside gens's store. It never fetches: a missing pin or checkout is an error naming `gens sync`. `watch` names:
   - `gens.ncl` and `gens.lock`;
   - the gens binary;
   - each path registry's `gens.ncl`;
   - the files and globs `files.ncl` and `glob.ncl` read.
2. Registry indexes on disk. When gens resolves a registry whose manifest names its packages, it writes the index as `main.ncl` into the checkout: through a temporary file and a rename, when the file is missing or differs. gens evaluates that file like any other. A manifest that names packages while its commit ships a `main.ncl` is an error. A path registry's index stays in memory and travels in `sources`.
3. `gens lsp` publishes gens's own errors and evaluation errors on `gens.ncl`, and leaves parse and type errors to nls. On `.ncl` files it answers hover with the output units a value writes, and leaves definition and completion to nls.
4. gens writes the nls configuration file at the project root, as a managed output.

## Gains

- nls on gens files: completion, definition, and diagnostics without false errors. Hover shows Nickel's view, and gens's lineage beside it.
- Import resolution in one place: the function that sets up gens's evaluation also answers nls.
- No machine paths in the repository; one new root file.
- No manual step after `gens update`, a gens upgrade or an edit to a file gens reads: watched files re-apply.
- The nls changes name nothing of gens. Any tool that sets up Nickel's sources itself, organist or an embedder of `nickelfs://`, can answer the same command.

## Costs

- Six nls changes: the command, per-project worlds, watching, analysis drop, per-root evaluation and `nickelfs://` lookup. The per-project worlds are the largest. Upstream acceptance is unknown.
- gens writes into its store checkouts, which until now held fetched content only.
- Opening a repository runs a command it names, as direnv and mise do; nls may need a trust step.
- `evaluate = false` also stops background evaluation of other `.ncl` files under the root.

## Positioning

The design is rust-analyzer's discover command applied to Nickel, with one difference: the answer carries file contents, as pkl-lsp's readers do, in the shape of the core's embedder setup. Upstream already accepted the virtual files, and its maintainer floated preloading content.

## Decisions

| # | Decision | Goals | Recommendation | Rejected |
|---|---|---|---|---|
| D1 | How nls learns a gens project | L1, L3, L5, G8 | A project command answering with core's source setup | Lowering gens into Nickel packages: a second resolution model to keep equal, `Nickel-pkg.ncl` and `Nickel-pkg.lock` at the root, package metadata invented for wrappers, staleness between syncs |
| D2 | Where the command is named | G7, L4 | A committed configuration file nls finds upward, written by gens | An editor setting: nls stays broken in every editor without it, and the nickel VS Code extension sends no settings |
| D3 | Several projects in one nls | L1 | One world per project; files outside every project go to the world that imported them | One project per nls instance: a server cannot refuse a file, and the editor routes before nls runs |
| D4 | The registry index | L1, L5 | Written into the store checkout during resolution; gens evaluates the same file | An in-memory index sent to nls: definitions open a missing file, and an empty buffer an editor opens replaces the index |
| D5 | Diagnostics and hover on `gens.ncl` | L2 | nls: parse and type errors, definition, completion, Nickel hover. gens lsp: gens and evaluation errors, lineage hover. Background evaluation off for the root | Both servers publishing every error |
| D6 | Keeping nls current | G8 | Client-registered watching of the answer's files, re-apply with invalidation | Restarting nls by hand |
| D7 | Network from the language server | L1 | Never: missing pins or checkouts are errors naming `gens sync` | Fetching during `didOpen` |

## Open questions

- A store file opened directly, without being imported in the session, resolves `import gens` against the current project's core, which can be the wrong version, without an error.
- A path registry's index, as in loqui's own repository, lives in memory at a tracked path; a definition into it opens a missing file.
- Unsaved edits to `gens.ncl` reach nls's project only on save.
- In editors that start one server per root, as lsp-mode, a store file a jump opens may start a fresh instance that knows no project. Whether the nickel client declares itself multi-root, so one instance receives store files, is per editor.
- Whether nls asks for trust before running a repository's command, and how a machine grants it.
- Upstream: whether the maintainers take the command, the per-project worlds and the watching, or the fork carries them.

## Sources

- rust-analyzer: `workspace.discoverConfig` documentation; issues #8521, #14402, #14735, #19874.
- gopls: `GOPACKAGESDRIVER` (`golang.org/x/tools/go/packages`); issues #45607, #57979; vscode-go#2715.
- pkl-lsp source: project resolution and `pkl-lsp:` URIs; issues #91, #134.
- clangd#1516; hedron `compile_commands.json` extractor; rules_rust rust-analyzer integration.
- Nickel: manual, package management; PRs #1795, #2685, #2738; issues #1557, #1585, #2180, #2217, #2322, #2362, #2745.
- nickel source at the gens pin: `lsp/nls/src/{world.rs,background.rs,files.rs,contracts.rs}`, `core/src/cache.rs`, `core/src/package.rs`, `package/src/{manifest.rs,lock.rs,snapshot.rs}`, `cli/src/{input.rs,package.rs}`.
- gens source: `src/registry.rs`, `src/graph.rs`, `src/files.rs`, `src/host.rs`, `src/fetch.rs`, `core/main.ncl`.
