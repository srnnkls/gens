# What gens says about where a value comes from

Status: Decided 2026-12-14.

## Summary

`gens explain` (now `gens trace`), sync's report lines and gens lsp's hover answered "where does this value come from?" with one line per unit, `ADDRESS ← ORIGIN @ REGISTRY COMMIT[, set in gens.ncl] (STATUS)`. Of eleven addresses sampled in this repository and the scrut suite, five get a correct answer: tables, lists and files gens writes values into answer "not owned", a `gens.Init` field set in `gens.ncl` loses "set in gens.ncl", and no answer names a value, a file and line, or what the next sync writes.

The design fixes the facts first and then the wording, and persists one addition, the values gens adopted without writing them:

- A value the registry-only evaluation takes from the project, a `gens.Init` or contract-only input, counts as the project's; every other source stays decided by comparing the registry-only evaluation with the merged one.
- `explain` and hover answer every unit an address covers, by one rule.
- Answers name the value, the state of the file against what gens wrote and against what the next sync writes, how gens keeps the value, and the resolution of a conflict; sync lines name old → new. One phrase per state, way of keeping and resolution serves `trace`, hover and sync alike, written on the type it describes.
- Answers print the default's location and the override's `FILE:LINE` where the value has a position of its own, and no location where it does not.
- `explain` becomes `trace`; labelled lines replace `←` and `@`; hover becomes markdown that renders in lsp-mode, eglot, Neovim, Helix and VS Code; `textDocument/declaration` in written files opens the default.

A value a package computes from project values (`package.license` from `license.terms`) names no project input, and an override equal to the default reads as the default: both need mechanism the design does not add.

## Question

What should gens say when asked where a value comes from, on the command line and in the editor, and what data does it need to say it?

Goals: G2 (`docs/study.md`) transparency and lineage, measured as correct answers over a fixed sample and printed file:line of the definition that won; G4 co-ownership, foreign edits reported with what gens wrote beside what the file holds; G7 rules and terms a reader must know; G8 manual steps to find what an update changes; L2 (`docs/lsp-coexistence-study.md`) gens lsp stays an add-on, no feature answered twice, no per-client code.

## Prior art

- Location per layer is rare. git (`config --show-origin`), cargo (`config get --show-origin`), npm, pip and NixOS name only a file; a NixOS user: "(only file sadly ... no line number)". CUE's conflict errors give `file:line:col` per conjunct; rustc's diagnostics give a header, a `-->` location and notes into other files.
- The chain with values: npm keeps losers as comments, `; fund = true ; overridden by project`; cargo's merged arrays name each element's origin; nixos-option shows Default beside Value; NixOS separates "Declared by" from "Defined by".
- Drift: Terraform plans against three states (last written, on disk, next write), prints `old -> new`, counts hidden unchanged siblings and reports changes outside Terraform in their own block. dpkg keeps "a checksum of the last installed version" of each conffile; chezmoi stores "a SHA256 of the entry's contents, rather than the full contents" and compares last written, actual and target.
- Conflicts close with their resolution: Kubernetes server-side apply names the other field manager (`conflict with "kubectl": .spec.replicas`) and lists three ways out; NixOS suggests `lib.mkForce`.
- Wrong container answers exist elsewhere: `cargo config get build` shows a value `config get build.jobs` contradicts; `ruff --show-settings` names a settings file that did not supply the value.
- Modern output (clig.dev, miette, the OSC 8 hyperlink convention): one data model, several renderers, plain output for `NO_COLOR`, `TERM=dumb` or a pipe, the actionable item last.
- Editors: hover is the one surface all five clients show beside the format's own server; lsp-mode, Neovim and VS Code merge hovers, Helix cycles servers, eglot needs a multiplexer (rassumfrassum) that sends hover to its first server only. Location requests (definition, declaration, references) merge everywhere. Safe markdown: paragraphs, bullets, inline code, fenced blocks, `---`; tables (Helix), headings (Neovim adds its own) and `command:` links are not. Inlay hints are off by default or stripped to text in three clients; Helix and eglot have no code lens. nixd keeps "declared by / defined by" in its data; CUE's language server answers definition with every place a value is defined.
- Nickel: `merge_fields` keeps the winning value, position and priority and drops the loser's; contracts are unioned without sides; the doc is left-biased. `nickel query` and nls hover show the merged field only. nickel-lang/nickel#235, "Provenance, aka where did this attribute come from", is open since 2020.
- Ansible decides a setting changed by its origin: `changed = (origin not in ('default','REQUIRED') ...)`.

## Where the project stands

- `.gens/state.ncl` holds, per file, meros's hashes (never values), `origins` and `sources` per recorded unit (list elements as `licenses.allow[="MIT"]`), registries with full commits, containers, and the hash of a file written whole. `sources` is written only when not Registry.
- Sync evaluates the registry layer alone (`proposals`, `Evaluation::Partial`, `src/registry.rs:79-91`) and the merged project; `note_project_values` (`src/declaration.rs:79-105`) keeps one bit, Project when the registry-only result is missing or differs, and drops the registry value and position. `inputs` (`src/registry.rs:727-785`) puts the project's own value into the registry-only pass for `gens.Init` and contract-only fields, so `package.repository` compares equal and reads as the registry's.
- `explain` matches a recorded unit exactly (`src/state.rs:67-70`), or a file written whole for an address without `#` (`src/explain.rs:76-79`); hover lists every covered unit through `UnitPath::covers` (`src/lsp.rs:410-421`). A seeded file written whole never reports "seeded".
- `Split::unit` folds the value's own position and a key-name fallback (`src/registry.rs:926`) into one `Definition`; the key name may sit on either merge side or in `core/main.ncl`.
- Hover in written files reads state only; gens lsp caches an evaluation per project, invalidated by Nickel edits and saves.
- Only scrut pins the text: 9 explain lines, 57 sync report lines, 12 init lines; no Rust or lsp test asserts it.

Sample: `Cargo.toml#lints.clippy.todo`, `Cargo.toml#package.repository`, `deny.toml#licenses.allow`, `.github/workflows/ci.yml`, `mise.toml#tools.rust`, `rust-toolchain.toml#toolchain.channel`, `Cargo.toml#package.license`, `package.rust-version` with `mise.tools.rust.version` set in `gens.ncl`, `rustfmt.max_width` set in `gens.ncl` to the default's value, `golangci.json#prefix` from a fact, a list element the file added by hand. Today: 5 of 11 correct, 0 printed locations.

## Design

### 1. Facts

- Source: a unit whose registry-only value lies outside every registry directory, gens's core and the packages gens generates is Project: `inputs` gave it from the project, as a `gens.Init` field, which `unset` makes the project set, or a contract-only one; a contract-only field another merged package fills lies in that package and keeps the value rule. Everything else keeps the value rule, and an input keeps its seeding policy. Unregistered keeps its meaning, a package without a provider registry.
- Addressing: an address answers every unit it covers, for `explain` and hover alike, grouped by default and project part; a list answers per element whether gens wrote it or the file added it; a `'Members` table lists the keys the project owns inside it. "not owned" remains for an address that covers no unit.
- A seeded file written whole reports "as gens wrote it" while it holds its seed, and "seeded by gens, the project's since" once the project edits it.

### 2. States

From a dry plan, as `sync --check` computes it; the last written value is known by hash only:

- unchanged: the file holds the value as gens wrote it;
- replaced: the file holds what gens wrote, the next sync writes another value;
- conflict: the file holds a value gens did not write, set before gens or edited since, or lacks one gens wrote; the answer names what the next sync would write and ends with the resolution, toward the file or toward the package (decision P9).

### 3. Locations

Sync keeps the registry-only value's own position and the winner's own value position apart from the key-name fallback; nothing goes into state. An answer prints:

- the default: registry, commit, `FILE:LINE` of its own value; for a `gens.Init` field, "no value" at the package field;
- the project's part, when the source is Project: "set in `FILE:LINE`" when the winner's own position lies outside every registry directory, gens's core and the packages gens generates, with its real file (`gens.ncl` or a file it imports); otherwise "changed through the package from values the project sets", without location.

A key-name span is never printed as a value's location; go to definition may still jump to it.

### 4. Wording

Example renderings (paths from this repository; lines illustrative):

```
$ gens trace 'Cargo.toml#package.repository'
Cargo.toml#package.repository = "https://github.com/srnnkls/gens"
  as gens wrote it
  set in   gens.ncl:16
  default  none, an input the project sets; loqui 613f0bb
  path     cargo.package.repository, kept in sync

$ gens trace 'rustfmt.toml#max_width'
rustfmt.toml#max_width = 120
  edited since gens wrote it; the next sync would write 100
  default  100, loqui 613f0bb gens/rust/rustfmt.toml:2
  path     rustfmt.max_width, kept in sync
  to keep 120, run gens sync --keep; to write 100, run gens sync --replace

$ gens trace 'mise.toml#tools.rust'
mise.toml#tools.rust: 3 values, as gens wrote them
  components  "clippy"     default, loqui 613f0bb gens/rust/mise.toml:5
  components  "rustfmt"    default, loqui 613f0bb gens/rust/mise.toml:5
  version     = "1.100.1"  default, loqui 613f0bb gens/rust/mise.toml:5

$ gens sync
rustfmt.toml#max_width: 100 → 120, set in gens.ncl:20
Cargo.toml#lints.clippy.print_stdout: created "deny", set in gens.ncl:21
Cargo.toml#lints.clippy.unwrap_used: created "warn", loqui default
```

The first line answers alone: address and value in the file's syntax. The state follows, with the next sync's value, then one line per part, the Nickel path to override the value at with how gens keeps it (kept in sync, seeded once, frozen as one value), and the resolution; an address without a unit says when gens created the file, which goes once nothing gens wrote is left in it. Columns align within an answer. Color marks state and dims locations on a terminal; `NO_COLOR`, `TERM=dumb` and a pipe give the same lines without escapes.

Hover in a written file, markdown:

```
`"https://github.com/srnnkls/gens"`, set in [gens.ncl:16](file:///…/gens.ncl#L16), as gens wrote it

- default: none, an input the project sets; loqui 613f0bb
- path: `cargo.package.repository`, kept in sync
```

Its first line serves echo areas and ElDoc alone; the current value comes from the editor's buffer, and the answer says when its parts come from unsaved Nickel buffers.

### 5. Editor navigation

- Definition opens the winner, as today; `textDocument/declaration` in written files opens the default. In TOML and YAML no other server answers declaration; yaml-language-server's definition on anchors merges with gens's in every client. Location requests reach eglot whatever the server order.
- Hover in a Nickel file also indexes the registry-only positions, so hover on an overridden default names what overrides it; the `gens.Init` rule applies there too. gens answers no location request in Nickel files, which nls serves.
- No inlay hints and no code lens.

## Gains

| Metric | Today | Facts and wording (1, 2, 4) | Full design (1–5) |
|---|---|---|---|
| G2 correct of 11 | 5 | 9 | 9 |
| G2 printed file:line of the winner, of 11 | 0 | 0 | 4, plus the members of two containers |
| G4 beside the file's value | status | status and next-sync value | status and next-sync value |
| G8 to see what an update changes | `sync --check`, then `explain` per line | `sync --check` prints old → new | same |
| L2 answered twice / per-client code | 0 / 0 | 0 / 0 | 0 / 0 |
| Persisted additions | – | none | the adopted units (P10) |

## Costs

- Rules grow from 3 to 4: the source rule with its `gens.Init` case, one addressing rule, the placement rule, the three states; today's 3 are the source rule, exact addressing in `explain` and `covers` in hover. Terms grow from about 8 to about 13 while the two symbols go: G7 does not improve; the answers do.
- The scrut pages change: 9 explain lines, 57 sync lines, 12 init lines.
- `explain` evaluates the project as `sync --check` does (0.07–0.10 s in this repository); when the project does not evaluate, it answers from state alone and says why the parts are missing. State written before the source fix carries old sources until the next sync.
- gens lsp's evaluation is not invalidated by a sync in a terminal or a `gens.lock` change, so a hover may show the parts of a generation never written; the states label them "next sync".
- In eglot, gens's hover shows only with gens as the multiplexer's first server, where the format server's hover is lost; a client limit.

## Positioning

Two-layer provenance views exist (nixos-option, Helm, Ansible); per-file hash drift exists (dpkg, chezmoi); declared-by and defined-by exist (NixOS, nixd). gens applies them per key in files it shares with the user, and answers declaration and definition from a generated config file, which no other language server does.

## Decisions

| # | Decision | Goals | Recommendation | Rejected |
|---|---|---|---|---|
| P1 | Source of project inputs | G2 | Project when the registry-only value lies outside every package directory, as an input the project sets; the value rule elsewhere | Source by the winner's location: it reads computed values (`package.rust-version` from `mise.tools.rust.version`) as the package's, and overrides in imported files as the registry's |
| P2 | Addressing | G2, G7 | One rule for `explain` and hover: an address answers every unit it covers; lists per element, gens's or the file's | Exact matching in `explain`, which answers "not owned" for tables, lists and files gens writes values into |
| P3 | States | G4, G8 | Unchanged, replaced, conflict from a dry plan, with the next sync's value and a conflict's resolution | Values in `.gens/state.ncl`, which copies file contents into a committed file to show what gens wrote in a conflict |
| P4 | Sync lines | G8 | old → new and the part that set the value, one line per change | A sync line that names only the origin, leaving values to `explain` |
| P5 | Renderers | G7, L2 | One terminal renderer (plain without escapes off a terminal) and one markdown hover renderer | `--json` and OSC 8 links now: no consumer yet |
| P6 | Locations | G2 | Keep the registry-only position and the winner's own value position apart from the key-name fallback; print them, never the fallback; nothing persisted | A merge hook in the Nickel fork recording every operand: a permanent patch for layers the project's rules exclude, and still blind to computed values |
| P7 | Editor | L2, G2 | Markdown hover, definition to the winner, declaration to the default in written files, Nickel-file hover over overridden defaults | Inlay hints and code lens: off or stripped in three clients, so they could only repeat hover |
| P8 | Command name | G7 | `gens trace`: a verb that names following a value to its source | `explain`, which names no provenance; `blame`, git's per-line authorship |
| P9 | Resolving a conflict | G4, G7 | One rule, two sides, for `init` and `sync`: `--keep` writes the file's value into `gens.ncl` as an override where a registry's package sets it at a field, `--replace` writes the package's, including over a deletion; `--adopt` takes over values the file and the package agree on and writes nothing; each records what it settles as gens's |
| P10 | Adopted values | G2, G4 | `.gens/state.ncl` notes the units gens recorded without writing them, adopted by any of the three flags, until gens first writes them; answers say "adopted by gens as the file held it" where they would say "as gens wrote it" | Nothing persisted, which reads an adopted value as one gens wrote, a value it never checked against a write of its own | `--adopt`, named for keeping but writing the package's value, beside an `init`-only `--keep` that left kept values unrecorded and edits unhandled |

All ten decisions ship together, P1 and P2 with the seeded status fix as their bookkeeping.

## Open questions

- Naming the project value a computed value read (`package.license` from `license.terms`): needs dependency tracking through Nickel evaluation.
- The equal override (`gens.ncl` sets a default's own value): visible only by location, which P1 rejects as a source signal.
- What gens wrote, in a conflict: needs meros to export its hash.
- A role for units gens's core layouts write: core files carry no absolute name in `Claim.defined`.
- The fact a default read (`go.mod` behind `go.module`).
- Invalidating gens lsp's evaluation on a terminal sync or a `gens.lock` change.
- Equal defaults from two packages, which Nickel merges silently, and `| force` in `gens.ncl`, which decision 11 rejects but gens accepts.
- `--json` and OSC 8 links once a consumer appears.

## Sources

- git-config `--show-origin`: https://git-scm.com/docs/git-config
- cargo `config get --show-origin`: https://doc.rust-lang.org/cargo/reference/unstable.html
- mise `config ls`: https://mise.jdx.dev/cli/config/ls.html
- NixOS option inspection: https://fzakaria.com/2024/07/28/nixos-option-inspection.html, https://discourse.nixos.org/t/nixos-option-inspection/49779, https://github.com/NixOS/nixpkgs/issues/301008, https://raw.githubusercontent.com/NixOS/nixpkgs/master/lib/modules.nix
- Kubernetes server-side apply: https://kubernetes.io/docs/reference/using-api/server-side-apply/#conflicts
- Kustomize origin annotations: https://kubectl.docs.kubernetes.io/references/kustomize/kustomization/buildmetadata/
- Terraform changes outside Terraform: https://log.martinatkins.me/2021/05/19/changes-outside-terraform/
- dpkg conffiles: https://raphaelhertzog.com/2010/09/21/debian-conffile-configuration-file-managed-by-dpkg/
- chezmoi: https://www.chezmoi.io/developer-guide/architecture/, https://www.chezmoi.io/reference/commands/status/
- Ansible config origins: https://raw.githubusercontent.com/ansible/ansible/devel/lib/ansible/cli/config.py
- clig.dev: https://clig.dev/; miette: https://github.com/zkat/miette; OSC 8: https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda
- Nickel provenance: https://github.com/nickel-lang/nickel/issues/235
- LSP 3.18 specification; Helix, Neovim, lsp-mode, eglot and rassumfrassum, VS Code languageclient, rust-analyzer, CUE `cue lsp`, terraform-ls, nixd, taplo and yaml-language-server sources as of 2026-12-14.
- npm `config ls`, CUE conflict errors, Terraform `plan`, rustc diagnostics: run or read 2026-12-14.
