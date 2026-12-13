# Who reports errors on gens.ncl

Status: Decided 2026-12-13: E1–E7 as recommended; E3 shares nls's conversion through a crate in the Nickel fork's workspace.

## Summary

Two language servers run on `gens.ncl`: stock nls and `gens lsp`, its add-on. Today nls reports parse and type errors, gens lsp reports evaluation errors and gens's refusals, and gens's driver answer turns nls's evaluation off for the project. Moving every diagnostic on `gens.ncl` to gens lsp and silencing nls there would give one owner per file, but it trades false errors for false cleans, and silencing nls portably needs a presence check nls cannot do itself.

The design keeps the split and makes it hold:

- nls reports the parse and type errors of `gens.ncl` itself and of every other open file; gens lsp reports every other error its evaluation hits, a registry file's parse error included.
- gens lsp publishes Nickel's structured diagnostics, with ranges and labels, instead of one point scraped from rendered text.
- gens lsp evaluates the open documents it holds, `gens.ncl`'s draft from the first parse on, and publishes layout refusals at their unit.
- nls tags its diagnostics `source: "nickel"`; gens lsp tags its own `source: "gens"`.
- nls's evaluation stays off under a gens root, because gens's evaluation of `gens.ncl` is a different program from a plain Nickel evaluation of it.

A switch that hands `gens.ncl`'s static errors to gens lsp while it serves the root stays an open question.

## Question

Is "gens lsp owns every diagnostic on `gens.ncl`, nls owns completion, definition and hover" a cleaner boundary than the split by error kind? If so, how is nls silenced, and how does gens lsp produce structured diagnostics?

Goals: L1 nls works on gens files; L2 gens lsp stays an add-on, no feature answered twice; L3 nothing in nls or core names gens; L4 no machine state in the repository, no new file in it; L5 one place encodes gens's import resolution; G7 (`docs/study.md`) rules an author must know; G8 (`docs/study.md`) no manual step after an update. L1 counts false errors and false cleans; L2 counts double publishers and per-editor code.

## Prior art

- LSP 3.17: each server owns its diagnostics. "Newly pushed diagnostics always replace previously pushed diagnostics" and "There is no merging that happens on the client side." `DiagnosticOptions.identifier` names "an optional identifier under which the diagnostics are managed by the client", for several sets from one server.
- One server owning every diagnostic beside another server for navigation is established in both directions. basedpyright's `disableLanguageServices` runs it "only as a type checker" beside another server. Ruff's documentation silences Pyright with `analysis.ignore: ['*']` and keeps Pyright for hover; Pyright's type errors are then lost. Classic Svelte and Deno (`deno-ts`) publish every class on their files, the underlying language's included.
- Splits by error kind live inside one server: rust-analyzer keeps native diagnostics and `cargo check` results in separate stores with separate switches and sources; nls publishes static errors, then evaluation errors only when static checks are clean. Across two servers the split goes by layer or tool (Vue's compiler errors in vue_ls and types in tsserver; ESLint beside tsserver), each with a rule keeping the classes disjoint.
- Silencing one server on one file is per-editor work:
  - lsp-mode's `lsp-diagnostic-filter` applies to pushed diagnostics only; the pull path skips it.
  - Eglot runs one server per buffer; two need a multiplexer such as rassumfrassum, which merges diagnostics.
  - Neovim keeps push and pull in separate namespaces per client.
  - Helix's `except-features = ["diagnostics"]` applies per language, Zed excludes whole servers, and VS Code needs extension middleware.
  
  A server-side switch works in every client and also silences the server where the owner never runs.
- Neovim #37936 (push and pull diagnostics overwrote each other) and iron-lang #360 (a server that advertises pull and pushes shows every diagnostic twice in Neovim 0.12 and Zed) record duplicates from one server answering both channels.

## Where the project stands

- gens and nls build the same nickel-lang-core. gens's `load` of `gens.ncl` runs `prepare_eval`, which parses and typechecks as nls does (`src/registry.rs:199`).
- gens's evaluation is `outputs_of` (`src/registry.rs:48`): it checks values a project must set, applies the core's `place` to the layouts merged with the project's options, deep-evaluates each merged package's `outputs`, and partially evaluates the registries' unmerged entries. nls's background evaluation deep-evaluates the file's value with `eval_permissive` and drops `MissingFieldDef`; on `gens.ncl` it would hit `gens.host`'s `fail_with`, skip `place`, and force values gens leaves alone.
- gens marks an error static by kind (`ParseErrors`, `TypecheckError`, `ImportError`, `src/nickel.rs:253`) and gens lsp drops static errors (`src/lsp.rs:462`). A parse error in an unimported file of a path registry, which `files::serve` parses, fails `gens sync` and reaches no editor; `gens resolve` fails on it and nls reports a missing dependency instead.
- gens lsp renders each error to text and scrapes `┌─ FILE:LINE:COL` back out (`src/lsp.rs:528`): one zero-width diagnostic per file, labels lost. gens's own refusals are strings without positions. Layout refusals (`gens.refuse`, `gens.alone`) are never published.
- Only `gens.ncl`'s unsaved text reaches gens's evaluation, and its first parse (`registries`, `src/registry.rs:134`) reads the saved file.
- nls publishes parse and type diagnostics unconditionally (`files.rs:78-97`), answers pulls from its last push, and sets no `source`. Its background worker builds a default world without the package map (`background.rs:62-70`). Its conversion from core diagnostics (`diagnostic.rs`, `codespan_lsp.rs`) lives in a binary-only crate.
- A failed `gens resolve` answers an empty map and watches `gens.ncl`, `gens.lock`, gens and the pinned store checkouts, not the registry directories.

## Design

1. Ownership. nls reports the parse and type errors of loading `gens.ncl` itself and of every other open file. gens lsp reports every other error its evaluation hits: evaluation errors, gens's refusals, and the parse and type errors of files nls does not check, as an unimported registry file or a registry manifest. gens marks an error static by where it arises (loading `gens.ncl`), not by its kind. An error with no label in an open file lands at the start of `gens.ncl`, its labels as `relatedInformation`.
2. Structured diagnostics. gens keeps core's `Vec<Diagnostic<FileId>>` with file paths resolved; the CLI renders text from them, and gens lsp converts them with nls's own conversion, moved into a library crate both use: a main diagnostic at the first primary label in the file, a hint per other label in it, `relatedInformation` for labels in other files, notes appended, `source: "gens"`.
3. What gens lsp evaluates. `gens.ncl`'s draft reaches the first parse. The Nickel sources of gens's main context that gens lsp holds as documents are evaluated from their buffers; a change or save of any of them re-evaluates.
4. Refusals. gens's refusals carry the spans gens already holds (`name_position`, `Claim.defined`, `Sources::definition`); layout refusals land at their unit's span; a refusal without a span lands at the start of `gens.ncl`.
5. Sources. nls tags its diagnostics `source: "nickel"`.
6. Watching. A failed `gens resolve` also watches the registry directories named so far, so fixing a registry file asks again.
7. Evaluation. gens's answer keeps `evaluate: false`.

## Gains

- Every error that fails `gens sync` has a publisher when gens lsp runs, located with ranges and labels (L1).
- No class has two publishers, with no per-editor code and no new field in the driver answer (L2, L3, G8).
- Each diagnostic names its server, so an editor shows which server reported what (G7).
- The reason for `evaluate: false` is gens's semantics rather than an nls defect, so fixing nls's worker leaves the decision intact (L5).

## Costs

- nls's conversion moves into a library crate of the Nickel fork's workspace, which gens takes from the fork's commit as it takes nickel-lang-core; upstream acceptance is unknown.
- Five rules: nls reports `gens.ncl`'s own static errors; nls reports every other open file's static errors; gens lsp reports every other error; nls does not evaluate under a gens root; evaluation errors need gens lsp.
- On `gens.ncl`, residuals remain:
  - r1 a failed resolve gives nls an empty map, so nls reports false missing dependencies beside gens lsp's real cause;
  - r2 an import only the `Nickel-pkg.ncl` driver resolves fails gens's load statically and has no publisher;
  - r3 an unsaved `gens.ncl` runs ahead of nls's map until save, so one import shows a false error or two publishers;
  - r4 nls answers both push and pull, so clients taking both may show its list twice (inferred);
  - r5 without gens lsp, evaluation errors and refusals do not show; with gens lsp alone, `gens.ncl`'s static errors do not;
  - r6 `evaluate: false` covers the root, so a Nickel project's own files beside `gens.ncl` get no evaluation errors from either server;
  - r7 sources gens lsp does not hold as documents (a path registry outside the root, files `files`/`glob` read, manifests) are read from disk until `gens.ncl` changes.

## Positioning

The split by provenance follows layered servers such as Vue's and ESLint's, where each server reports what it alone computes. Splitting one language's static and evaluation errors across two servers has no precedent found; it rests on gens and nls computing the static phase with one core over one package map, and on gens's evaluation differing from a plain one.

## Decisions

| # | Decision | Goals | Recommendation | Rejected |
|---|---|---|---|---|
| E1 | Ownership on `gens.ncl` | L1, L2, G8 | Split by provenance (design 1) | gens lsp owns every diagnostic and nls is silenced, by a client filter or a driver-answer switch: per-editor code or a new field, and a broken `gens.ncl` shows clean wherever gens lsp does not run |
| E2 | Evaluation of `gens.ncl` | L1 | gens lsp only; `evaluate: false` stays | nls evaluates with the package map and gens lsp reports only refusals: false errors from forcing values gens leaves alone, lost errors from `place` and layouts |
| E3 | gens lsp's diagnostics | L1 | Structured from core (design 2), converted by nls's conversion moved into a library crate of the Nickel fork's workspace, which nls and gens both use | Scraping rendered text; a copy of nls's conversion in gens |
| E4 | What gens lsp evaluates | L1 | Draft from the first parse, open documents it holds (design 3) | The saved file |
| E5 | Refusals | L1, G7 | Published at their spans, layout refusals included (design 4) | Strings at the start of `gens.ncl` |
| E6 | Server tags | G7, L3 | `source: "nickel"` in nls, `source: "gens"` in gens lsp | Untagged nls diagnostics |
| E7 | Watch on a failed resolve | G8 | The registry directories named so far (design 6) | Waiting for `gens.ncl` or `gens.lock` to change |

## Open questions

- A switch handing `gens.ncl`'s static errors to gens lsp while it serves the root: gens lsp records its presence in the project's cache directory, `gens resolve` watches the record and answers that nls leaves `gens.ncl` to another server, and nls publishes an empty list there. It removes r1–r4 and covers gens lsp alone. In exchange, while gens fails before loading `gens.ncl`, `gens.ncl`'s type errors have no publisher, a false clean where the design shows false errors. It also needs a presence record with liveness, one root normalization in both commands, the project directory created before the first answer, one answer field and one condition in nls. A crashed gens lsp leaves nls silent until a watched file changes, and a gens lsp in another editor session silences nls in this one. Weigh it by how often r1–r4 occur.
- r1: nls telling a failed driver from an empty map, so a failed resolve keeps nls's previous map or reports the failure.
- r2: a `gens.ncl` import only the built-in driver resolves.
- r4: nls answering on one channel, chosen from the client's capabilities.
- r5: running gens lsp wherever `gens.ncl` is edited; in Emacs, `+gens-file-p` requires `.gens/state.ncl`, so a never-synced project starts none.
- r6: nls evaluating the files under a root except those a driver's tool evaluates.
- r7: watching the sources gens lsp does not hold as documents.
- gens's evaluation stops at the first error; nls's `eval_permissive` collects several.

## Sources

- LSP 3.17 specification, diagnostics and pull diagnostics: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/
- basedpyright configuration (`disableLanguageServices`, `analysis.ignore`); Ruff editor setup with Pyright; Svelte language server README; `vuejs/language-tools` README and nvim-lspconfig `lsp/vue_ls.lua`; ESLint server; `denoland/deno` `cli/lsp/diagnostics.rs`; rust-analyzer configuration and `crates/rust-analyzer/src/diagnostics.rs`.
- lsp-mode `lsp-mode.el` (`lsp-diagnostic-filter`, pull path); Eglot manual, multi-server support: https://www.gnu.org/software/emacs/manual/html_node/eglot/Multi_002dserver-support.html; rassumfrassum: https://github.com/joaotavora/rassumfrassum; Neovim 0.12 `vim.diagnostic` and `vim.lsp` runtime; Helix languages: https://docs.helix-editor.com/languages.html; Zed configuring languages: https://zed.dev/docs/configuring-languages.
- neovim/neovim#37936; victorl2/iron-lang#360.
- nickel-lang/nickel #1974, #2166, #2338, #2356, #2493, #2742; nickel-lang-core `IntoDiagnostics` (`core/src/error/mod.rs`); nls `lsp/nls/src/diagnostic.rs`, `codespan_lsp.rs`, `files.rs`, `background.rs`, `world.rs`.
- gens `src/lsp.rs`, `src/nickel.rs`, `src/registry.rs`, `src/resolve.rs`, `src/files.rs`, `src/defaults.rs`; `docs/lsp-coexistence-study.md` (D5).
