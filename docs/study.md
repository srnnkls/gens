# gens: declared project setup, kept aligned with a registry

Status: Decided 2026-12-02; revised 2026-12-05 for gens 0.1.5.

## Summary

gens is a home-manager for projects. The name is Latin for a Roman clan: members share an ancestor and a name, and each keeps its own first name. A project declares its setup in `gens.ncl`: it imports modules from a central, pinned registry (loqui) and customizes them freely through Nickel merge. The `gens` tool realizes the declaration and keeps the project aligned with the registry: `init`, `sync`, `update`, `explain`, `--check`. It wraps two libraries:

- phora fetches registries through its shared git mirrors; gens pins them in `gens.lock` and writes whole files itself;
- meros owns values inside files the project shares with the registry.

Where home-manager owns whole files and refuses or clobbers the rest, the tool co-owns values inside the project's own files: it keeps the user's keys and comments, reports an edited managed value instead of overwriting it, retracts what a module drops, and traces every value to the module or the override that set it. It needs no Nix.

The tool replaces `bin/loqui` and `merge-lints`; phora stays a general file projector. A module owns whole files wherever the target tool lets config be layered, and values only inside files that cannot be split. mise stays the environment layer. The project's `hk.pkl` becomes one line that amends a loqui-owned module. A tool-native validity check runs after every sync.

## Question

Is the prototype the right design for declarative repository blueprints, given the current landscape? It consists of:

- Nickel fragments plus literal partial files, listed in a manifest;
- values split into units owned through meros;
- per-unit lineage;
- phora as eventual host;
- mise as the environment layer.

Where did devenv land, and does that change the mise decision?

Goals, with their metrics:

| # | Goal | Metric |
|---|---|---|
| G1 | Composition without inheritance: registry modules never override each other; the project's declaration is the one place that overrides | Sources per managed unit among modules (overlap is an error); overrides only from `gens.ncl` |
| G2 | Transparency and lineage | Managed units traceable to a fragment |
| G3 | No templates | Targets produced by templating or string building |
| G4 | Co-ownership | User keys and comments kept; foreign edits reported |
| G5 | Validation and gates | Error classes caught before or at sync; `--check` |
| G6 | Coverage of current tooling | loqui targets gens manages |
| G7 | Simplicity | Rules an author must know |
| G8 | Updatable | Manual steps after a registry update |

## Prior art

Environment layer:

- devenv 2.0 shipped in March 2026: a Nix C-API backend, per-attribute evaluation cache, a native process manager. The latest release is 2.4.0 (2026-09-24).
- Pace over the last twelve months: devenv made 16 releases and 2,713 commits; mise made 229 and 5,995. In November 2026 devenv had 47 commits, mise 638.
- devenv writes generated files whole: a store symlink, a one-time `seed`, or a `copy` on every shell entry. Everything beyond inputs is configured in Nix.
- mise composes by precedence: nearer files win per tool, env var, setting and task; `conf.d/*.toml` ranks below `mise.toml`; `include = ["git::…"]` shares config but credits included values to the includer.
- `mise.lock` pins tool artifacts (version, URL, checksum, provenance per platform) and nothing else. devbox, flox, pixi, proto and aqua also compose by precedence or by picking a single file.
- hk shares configuration through Pkl `amends` and `import`; it has no non-Pkl format.

Shared files:

- Kubernetes server-side apply is the closest model. Its merge markers live in the type schema: `atomic`, `set`, `map` with keys, and `granular`. Field managers own fields; a change by another manager is a conflict, which `force` resolves. meros's identities (Atomic, Set, Keyed, Members) correspond one to one, with a stricter policy: no shared ownership, and no silent transfer to the user.
- Three tools added partial-file merges into user files in 2026: mise `[dotfiles]` with `merge = true` (jdx/mise#14012), home-manager's experimental `mkImpureConfigMerger`, and standards-sync. None keeps a record that both retracts keys a source drops and tells a user edit from a stale value. Their limits:
  - mise reverts user edits on `apply` and accepts only absolute or `~/` targets.
  - home-manager loses comments.
- kpt is the closest combination: a git-pinned package with a field-level merge strategy. It handles only Kubernetes resources, and upstream wins silently.
- copier and cruft replay diffs. projen regenerates and fails CI on manual edits. nx migrates through code. Backstage scaffolds once. kustomize and `extends` (Renovate, tsconfig, ruff) compose by ordered override.
- Augeas, toml_edit, `blockinfile` and chezmoi `modify_` edit in place but record no ownership. Marker blocks remain the only common answer for line formats.
- Layering advice predates all of this: systemd drop-ins exist to "alter or add configuration settings for a unit, without having to modify unit files", and Kicksecure recommends "use configuration drop-in folders whenever available".

Configuration languages:

- Nickel, CUE and KCL merge equal values silently. Nickel priorities, Pkl `amends`, Jsonnet `+` and Nix `mkOverride` let one side win. Only Dhall's `∧` rejects any overlap, and its ecosystem is stale.
- CUE reports conflicts with `file:line` for both sides, including TOML inputs, but embeds only in Go.
- Pkl reads files by glob but cannot parse TOML.
- No language carries comments into TOML or YAML output.
- Nickel ships a stable Rust embedding crate; field punning (`include`) works in nickel-lang 2.2.0. Organist (Nickel plus Nix) has been dormant since 2024 and overwrites user edits.

## Where the project stands

- loqui today:
  - Of 35 targets on main, 26 are files only loqui writes, copied whole by phora.
  - `bin/loqui` builds `hk.pkl` as an f-string and merges `phora.toml` with tomlkit.
  - `merge-lints` replaces the whole lint table. Projects keep an old `hk.pkl` whose pinned `amends` URL drifts from the modules (the hk skew).
- gens 0.1.5 manages the Cargo workspace case and serves loqui's languages:
  - lints, rustfmt, `[workspace.package]`, profile, toolchain, cargo-deny;
  - meros units, per-unit lineage, `--check`, `--adopt`;
  - `gens init` writes or extends `gens.ncl` from a registry, keeps a project's own values as overrides (`--keep`) and sets values (`--set`);
  - registries are git repositories or directories whose `gens.ncl` names them and their entries; forge short forms (`github:owner/repo`) resolve through phora's forge table;
  - a package declares every value `| default` (`gens.defaults`), so a project overrides any value with a plain field;
  - templates are files with Nickel holes, imported as typed functions (`import "f.yml" as 'Template`, from gens's Nickel fork);
  - facts about the project are Nickel over files gens serves (`gens.files`, `gens.glob`), as `gens.facts.go.module` and the Cargo layout;
  - a fragment author learns 17 rules (20 before Nickel `include`).
- Running it on real projects:
  - A crate that grows into a workspace left empty `[lints.*]` parents, which Cargo rejects while `--check` passes. meros now removes a table its removals leave empty unless the table holds a comment.
  - A member selection built from raw glob strings missed members Cargo adds implicitly through path dependencies, and matched excludes written with `./`. The Cargo layout now follows Cargo's rules, path dependencies included, and a test compares it with `cargo metadata`.
  - Grain carried by fragment syntax drifts on a reformat. meros writes a newly created atomic map as a `[header]` table.
- meros gained named-member refinement during this work (commit `7cc0840`).

## Design

### One tool, one declaration

The project declares its setup in `gens.ncl`. The `gens` tool realizes it and keeps the project aligned with the registry. It replaces `bin/loqui` and `merge-lints` and works through two libraries:

- phora's git backend fetches registries into a store of read-only checkouts, one per commit; gens pins each in its own lock, `gens.lock`, and writes whole files itself. No project `phora.toml` or `phora.lock` is read, merged or rewritten. Only phora's cache of git mirrors is shared with a system phora, so a registry fetched once is fetched once for both. A project's own phora bindings stay in its `phora.toml`, untouched by gens.
- meros owns values inside shared files and keeps a committed record of them.

| Command | Does | Through |
|---|---|---|
| `init` | writes `gens.ncl` from a registry or appends packages to it, then syncs; `--keep` turns the project's own values into overrides, `--set` sets one | `gens.ncl` |
| `sync` | realizes the declaration: whole files and values in shared files | phora, meros |
| `update` | moves the registry pin, then syncs | `gens.lock` |
| `explain FILE[#UNIT]` | module, registry commit, or the override in `gens.ncl` | phora registry, meros record |
| `sync --check` | fails on anything to change, any edited managed value, any invalid result | phora, meros, the tools' own parsers |
| `sync --adopt` | takes values already present where a module declares them | meros |

A project's declaration:

```nickel
# project: gens.ncl
let loqui = import loqui in
{ registries.loqui.git = "github:srnnkls/loqui" }    # pinned in gens.lock
& loqui.rust
& {
  layouts."Cargo.toml".lints = 'package,             # a layout's option
  rust.lints.clippy.todo = "warn",                    # overrides a package default
}
```

A registry's root `gens.ncl` is its manifest, read as literal data before anything is imported: its `name`, the oldest `gens` it works with, the directory of each entry (`packages = { rust = "rust/gens" }`) and its own `registries`. Evaluated, the same file is the registry repository's own project declaration, importing itself by name. A package declares its values `| default` and its options with contracts, so a typo or an invalid option fails at evaluation and a project overrides by plain merge; a value the project must set is declared by its contract alone. Lineage gets a third origin: the tool evaluates the registry's entries alone and diffs against the merged declaration; a value that differs comes from `gens.ncl`.

### Generations are commits

A generation is a commit: `gens.ncl`, the registry pin in `gens.lock`, the record of managed values and the realized files change together. Rollback is `git revert` or `checkout`, after which `sync --check` passes. The record is committed with the files it describes, never separately; an uncommitted sync is a pending generation, which `--check` in CI catches.

### Grain follows the tool

A module owns whole files wherever the tool layers config, and values only inside files the tool cannot split.

- Whole files: `.config/mise/conf.d/loqui*.toml`, `.loqui/hk/`, `.loqui/python/ruff.toml`. The project's entry file is seeded once and holds nothing an update may change.
- The hk entry file is the single line `amends ".loqui/hk/config.pkl"`. The loqui-owned `config.pkl` carries the hk version pin, imports `gate.pkl`, glob-imports `lang/*.pkl` and sets `hooks`. A step defined in two loqui modules fails in Pkl itself.
- Shared files: `Cargo.toml` (lints, package keys, profile), `rust-toolchain.toml`, `rustfmt.toml` when the project has its own, later `pyproject.toml` and others. Values extend by default; `freeze` and `seed` mark the exceptions explicitly.
- Ownership sentence: a module owns the files it writes whole and the values it writes into shared files; everything else is the user's; a changed owned value is reported, never overwritten; in tools that layer config, the user's own file wins.

### Fragments and conditions

Inside a module, data that needs no condition stays a plain file in the target's format, placed by the module (`{ "deny.toml" = "deny.toml" }`) or imported into it. Logic that branches on the project or on an option is Nickel and receives both. Lint placement is such an option:

- `workspace` (default, as loqui's Rust guide prescribes): `[workspace.lints]` at the root, `lints.workspace = true` in members, `[lints]` in a single crate;
- `package`: `[lints]` in every package, no inheritance.

The host, not Nickel, enforces that two modules never write one value; Nickel's merge would accept equal values from both.

A layout, keyed by the file it owns (`layouts."Cargo.toml"`), places what packages write there by the project's facts. Facts are Nickel in the core library and in registries, over project files the tool serves before evaluation: `gens.files."go.mod"` by literal name and `gens.glob."**/Cargo.toml"` by literal pattern, as the tool finds them in the sources; a file the project lacks is absent. A fact is read lazily, so a project that never uses one never fails on it, and a project overrides a value defaulted to a fact with a plain field. What depends on what gens wrote stays in the tool as a mark: `gens.alone` refuses a member's `lints.workspace` while its `[lints]` holds lints gens did not write.

### Validity gate

After a sync, the tool's own parser checks every manifest gens touched or retired (`cargo metadata --no-deps`, `hk validate`). CI runs `sync --check`, never a forced sync.

## Gains

- One declaration replaces `bin/loqui`'s imperative merging of `phora.toml` and the hand-written `hk.pkl` (G3, G7).
- G8: `update` and `sync` carry a registry change into every managed file and value; the hk skew goes away (the one-line `hk.pkl` passes `hk validate` on hk 2.13.0 and 2.14.0 across a module bump).
- G4: user values in shared files survive; a changed owned value is reported instead of overwritten.
- G2: one `explain` answers for both grains: file to source and commit, value to fragment.
- Customization without forking: a project sets options, overrides any module default and extends lists in `gens.ncl`; an update keeps the overrides and moves everything else.
- G5: overlap between fragments, edited owned values and tool-invalid results fail before or at sync.
- G6: the same tool serves every language; whole files cover formats without an adapter (Pkl, Elisp, Zig, line formats).
- The environment layer stays fast-moving and TOML-configured.

## Costs

- G1/G4: in layered tools the user's own file silently overrides the module's layer: a `mise.toml` tool pin, a `ruff.toml` rule, a project hk step reusing a loqui step name. Tool-native explain commands show it; `--check` does not.
- A new tool to build and maintain, over phora's library API, whose stability as a dependency is unverified.
- Nickel remains a dependency and a language for the authors of conditional fragments.
- Per-package lint placement needs a guard: an existing `lints.workspace = true` with the `package` option is an error before anything is written, since Cargo rejects siblings of it.
- Projects on the current layout need a one-time migration: the old `hk.pkl`, lint tables written by the whole-table `merge-lints`, and loqui's bindings in `phora.toml`.

## Positioning

home-manager is the model: modules from a pinned source, one user declaration, a tool that realizes it and keeps it aligned. It owns files whole, though: it refuses a file it would clobber, and its experimental merger loses comments and overwrites edits. Nothing found reproduces unit co-ownership in files shared with a user, with a record that retracts and reports and with per-unit lineage. That part (meros, on the model of server-side apply) is the project's own contribution. Fetching, pinning and whole-file lineage belong to phora; the tool composes the two behind one declaration. The tools' own layering belongs to mise, hk and ruff.

Partly published, so no new vocabulary is needed: the layering principle (systemd, Kicksecure), selection plus mount placement (OpenRewrite `MergeYaml`, kustomize `target`), and git-pinned packages with field-level merges (kpt). Server-side apply's names should be used rather than coined.

## Decisions

1. Environment layer: keep mise. Goals: G6, G7. Rejected: devenv. It writes only whole files, fixes no shared-file problem, configures everything in Nix, and its pace fell to 16 releases a year against mise's 229. Revisit when a project needs system libraries or a hermetic toolchain.
2. Grain principle: whole files where the tool layers config, values only where it cannot. Goals: G1, G4, G7. Rejected: co-owning every user file (`mise.toml`, `ruff.toml`, `hk.pkl`), which multiplies shared files without a goal that requires it.
3. hk entry file: one line, `amends ".loqui/hk/config.pkl"`; pin, gate and language modules (`lang/*.pkl`) live in loqui-owned files; existing projects migrate once. Goals: G3, G8. Rejected: the f-string `hk.pkl`, and a seeded `hk.pkl` with a versioned `amends` URL, which fails on the first module bump.
4. Engine: one tool that wraps phora and meros behind a project declaration in `gens.ncl`, with `sync`, `update`, `explain`, `--check` and `--adopt`: a home-manager for projects. Goals: G2, G4, G7, G8. Rejected: building merges into phora, which turns a general file projector into a project-setup engine and puts merge entries into the consumer's `phora.toml`; and a hook pipeline (phora `on_change` triggering a separate merger), which splits lineage across two tools.
5. Lint placement: an option of the `Cargo.toml` layout, `workspace` by default, `package` on request, with a guard against an existing `lints.workspace = true`. Goals: G4, G8. Rejected: fixing one placement for every project.
6. Language: Nickel for the project's declaration and for module logic, with contracts on options and `| default` on module values so the project customizes by plain merge; plain files for module data. Goals: G1, G3, G5, G6. Rejected: no language, which cannot express options, conditions or customization across ecosystems; a TOML declaration with a fixed option set, which cannot override or extend module values; and Nickel for every data file, which makes authors learn it for plain data.
7. Grain markers: explicit (`freeze`, `seed`) where a fragment needs them, or a per-target schema in the manner of server-side apply. Goals: G4, G7. Rejected: grain from fragment syntax (inline versus standard tables). A reformat releases ownership in every project, and TOML treats both forms as one document.
8. Validity gate: the tool's own parser over every manifest gens touched or retired, after each sync; CI runs `--check`. Goal: G5. Rejected: `--check` alone, which passes manifests Cargo rejects.
9. Facts: Nickel over project files the tool serves by literal name or pattern, found in the sources before evaluation; decisions that depend on gens's own record stay marks the tool resolves at sync. Goals: G6, G7. Rejected: per-language providers in Rust, which put every ecosystem into gens's releases; `cargo metadata`, which needs Cargo and may install a toolchain during a sync; and staged evaluation that reads files a first pass names, which Nickel has no precedent for (nickel-lang/nickel#85, #623, #1865).
10. Registry manifest: the registry's root `gens.ncl`, which is also the registry repository's project declaration. Goals: G1, G7. Rejected: a separate `manifest.ncl` beside an index `main.ncl`, and Nickel's experimental `Nickel-pkg.ncl`, which is off in releases and requires fields gens has no use for.
11. Package values: every value `| default`, through `gens.defaults`; gens refuses one at any other priority and a fact or annotation inside `gens.defaults`. Goals: G1, G7. Rejected: `| force` overrides in projects.

## Open questions

1. Should `--check` fail when a user layer shadows a module value (mise, ruff, hk), using `mise config explain`, `ruff --show-settings` or hk's config sources?
2. Is phora's library (`config`, `projection`, `sync`, `lock`) stable enough to depend on, or does phora need a narrow embedding API?
3. Should comments in fragments be carried into targets? That needs comment-carrying declarations in meros.
4. Line formats (`.gitignore`, `.editorconfig`): whole-file or out of scope. Marker blocks are rejected.

## Sources

- devenv: `cachix/devenv` releases and milestones; https://devenv.sh/blog/2026/03/05/devenv-20-a-fresh-interface-to-nix/ ; https://devenv.sh/blog/2026/06/26/making-devenv-start-fast-and-the-whole-nixpkgs-with-it/
- mise: https://mise.jdx.dev/configuration.html ; https://mise.jdx.dev/dotfiles.html ; https://mise.jdx.dev/dotfiles/edits.html ; https://mise.jdx.dev/dev-tools/mise-lock.html ; jdx/mise#13986, jdx/mise#14012
- hk: https://hk.jdx.dev/configuration.html
- Other environment managers: https://flox.dev/docs/concepts/composition/ ; https://pixi.prefix.dev/latest/reference/pixi_manifest/ ; https://moonrepo.dev/docs/proto/config ; https://aquaproj.github.io/docs/reference/config/ ; https://www.jetify.com/docs/devbox/configuration ; https://www.cecg.io/blog/nix-shell-vs-mise
- Nix: nixpkgs manual (module system, option types, `mkOverride`); `nix-community/home-manager` (`home.file`, `mkImpureConfigMerger`); Organist (`nickel-lang/organist`)
- Shared files: Kubernetes server-side apply documentation (field management, merge strategy markers); `kptdev/kpt`; `ortho-code/standards-sync`; `xvik/yaml-updater`; https://docs.openrewrite.org/reference/yaml-format-reference ; https://github.com/max-sixty/worktrunk/issues/4113
- Scaffolding and extends: https://copier.readthedocs.io/en/stable/updating/ ; https://cruft.github.io/cruft/ ; https://nx.dev/docs/features/automate-updating-dependencies ; https://backstage.io/docs/features/software-templates/ ; https://docs.renovatebot.com/config-presets/ ; https://docs.astral.sh/ruff/settings/#extend ; https://www.typescriptlang.org/tsconfig/#extends ; https://augeas.net/docs/lenses.html
- Layering: https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html ; https://www.kicksecure.com/wiki/Configuration_Files ; https://www.debian.org/doc/debian-policy/ch-files.html
- Languages: nickel-lang/nickel#747, nickel-lang/nickel#2177; cue-lang/cue#1180, cue-lang/cue#3102; Pkl language reference (`amends`, `import*`)
- Project: loqui `blueprints/`, `bin/loqui`, `languages/rust/quality.md`, `languages/rust/modules.md`; phora `README.md`; meros `README.md`; the prototype in this repository (`src/`, `nickel/`, `registry/`, `tests/scrut/`)
