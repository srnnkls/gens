# gens

*gēns • a clan*

> Latin *gēns* ("clan, house"): a Roman family whose members share an ancestor and a name,
> and each keeps a first name of their own. From Proto-Indo-European *ǵenh₁- ("to beget").
>
> Pronunciation: /ɡẽːs/ (Classical), /d͡ʒens/ (Ecclesiastical)

## About

gens keeps a project's setup aligned with a shared registry of packages. A project declares its
setup in `gens.ncl`, a Nickel file that merges packages from a registry and customizes them, and
`gens sync` writes what those packages declare into the project's files: lint tables into
`Cargo.toml`, a `rustfmt.toml`, a toolchain pin, a `deny.toml`.

The files stay the user's. gens edits them in place through
[meros](https://github.com/srnnkls/meros) and leaves alone every key and comment it did not
write; what it did write goes into a record, `.gens/state.ncl`, committed with the files. A
managed value the user has since changed comes back as a conflict and is never overwritten.
Values a package drops get removed. Ask about any value and gens names where it is defined, the
path a project overrides it at, and whether `gens.ncl` set it.

Reach for it when several projects follow one set of conventions and each still needs its own
exceptions — the case where copied config drifts and regenerated config eats local edits.

## Installation

gens builds from source with Rust 1.100 or newer:

```sh
cargo install --locked --git https://github.com/srnnkls/gens
```

## Getting started

A registry is a repository of packages; this repository ships one, `registry/loqui`, with a
`rust` package. A project's `gens.ncl` declares the registries it uses under `registries`, then
imports each by name:

```nickel
let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& { cargo.lints.clippy.todo = "warn", license = { spdx = "MIT", private = false } }
```

`registries` is read before anything is imported, so it holds literal data: `git` with one of
`branch`, `tag`, `rev` or `version` and optionally the `dir` inside the repository, or a `path`
relative to the project. `git` takes a URL or a forge's short form, as `github:srnnkls/loqui`, for
the forges phora knows: `github`, `gitlab`, `codeberg`, `sr.ht` and `bitbucket`.

`version` takes the newest tag in a range of versions:

```nickel
registries.loqui = { git = "github:srnnkls/loqui", version = "0.3" }
```

A range reads as in Cargo, so a bare version is a caret range: `"0.3"` allows every `0.3.x`, and
`">=0.2, <0.4"` combines bounds. Only a tag that is a whole version counts, `X.Y.Z` or `vX.Y.Z`,
and a prerelease only where the range names one of the same version. gens 0.5.0 and older refuse
`version` as an unknown field, so a project or registry using it names a newer gens in its `gens`.

`gens init` writes that file, declaring the registry by the name its manifest gives it, at the
`--branch`, `--tag`, `--rev` or `--version` given, and syncs; run again with more packages, it
appends them to the chain of `&`. A failed sync leaves `gens.ncl` and `gens.lock` as they were. In a
project that already has its setup, the values it holds where packages declare others conflict;
`--keep` and `--replace` resolve them, and `--adopt` takes over those that already agree, as for a
sync ([Conflicts](#conflicts)), so
`--keep` lists the project's deviations from the registry in `gens.ncl`. `--set go.module=example.com/demo` writes a value
into `gens.ncl`, as for one a package leaves to the project, `--set go.module=@env:MODULE` takes
it from the environment, and `--set "license.terms:='Mit { holder = \"Ines Bakker\", year =
\"2024\" }"` writes a Nickel term; a sync leaving such a value out lists each with its `doc`.

In a terminal, `gens init` asks for each of these values `gens.ncl` leaves out. The question is the
value's `doc`, an enum contract is a list to pick from, and a default, as git's user name for a
license's holder, is the answer to accept or edit. An answer the contract refuses is asked for
again, and Ctrl-C leaves `gens.ncl` as it was. `--yes` asks nothing, as outside a terminal: values
with a default from the host take it, and the rest must be set.

Every command works on the nearest directory holding `gens.ncl`, from the current one up to the
repository's root, or on `-C DIR`.

```console
$ gens init --git github:srnnkls/loqui --version 0.3 rust
$ gens init loqui.python
```

Sync:

```console
$ gens sync
Cargo.toml#lints.clippy.allow_attributes: created "deny", loqui default
Cargo.toml#lints.clippy.dbg_macro: created "warn", loqui default
…
Cargo.toml#lints.clippy.todo: created "warn", set in gens.ncl:4
…
```

A git registry is pinned to a commit in `gens.lock`, committed with the project, and fetched
into a store every project shares: one read-only directory per commit under
`$XDG_CACHE_HOME/gens/sources`. A sync keeps every pin that still fits `gens.ncl`, though a branch
moves on or a newer tag comes into a range; a range edited to another that allows the pinned tag
keeps the pin too, and any other change of the revision pins anew. `gens update [NAME…]` moves
pins to their revisions' current commits, a range's to its newest tag, and names a newer version
that `gens.ncl` leaves out: `loqui: 003becd (v0.6.0) is current; v0.7.0 is available`. gens fetches
through [phora](https://github.com/srnnkls/phora)'s git mirrors, shared with a system phora.
`--registry NAME=DIR` stands in a local directory for a registry, for one run, without
fetching it or touching its pin.

gens's core library, `import gens`, comes with gens: every gens reads the one it was released
with, and `gens.lock` never pins it. Within a major release the core library only adds, so a newer
gens writes an older project's files as an older one did. Declaring a registry `gens` in
`gens.ncl` replaces it.

`gens = "0.3.0"` in `gens.ncl` names the oldest gens the project allows, as Cargo's
`rust-version`: a version, whose missing parts are 0, never a range. `gens init` writes the
running gens's. An older gens refuses the project, writing nothing, and names the gens to install:
`mise use -g github:srnnkls/gens@0.3.0`, or a project's own as a local mise override.
`gens.min_version` holds the newest such minimum among the project and its registries, as
written, for a package installing gens, as a CI step running
`mise use -g github:srnnkls/gens@%{gens.min_version}`.

A newer gens reads the `.gens/state.ncl` an older one left and rewrites it in the next sync; every
value stays gens's or the project's, with where it came from. An older gens may refuse the new
state. To upgrade a project, run `gens sync` before updating any registry, raise `gens` in
`gens.ncl`, and commit both files. Where a package changes a table the project edited in the same
sync that upgrades the state, gens cannot tell what of it gens wrote: a changed field conflicts,
and a dropped table stays with the project.

Each line is one value, addressed as `FILE#UNIT`, with what happened to it, its value before and
after, and who set it: a registry's default, or the line of `gens.ncl` that overrides it.
`--check` makes the same comparison without writing and exits 1 if anything would change, which
is the form for CI; it also needs every git registry pinned. `trace` follows the values at an
address, one value, a table, a list or a file, to where they come from: what the file holds,
whether gens wrote it so and what the next sync writes, who set it, and the registry's default
with its file and line:

```console
$ gens trace 'Cargo.toml#package.repository'
Cargo.toml#package.repository = "https://github.com/srnnkls/gens"
  as gens wrote it
  set in   gens.ncl:16
  default  none, an input the project sets; loqui 613f0bb
  path     cargo.package.repository, kept in sync
```

### Conflicts

gens writes a value only where the file holds what gens last wrote there, or nothing. Where a
file holds a value gens did not write, set before gens or edited since, or lacks one gens wrote,
the value is in conflict, and the sync writes nothing until each conflict is resolved:

- `--keep`, toward the file: gens writes the file's value into `gens.ncl` as an override at the
  path the package defines the value at, and records it as its own from then on.
- `--replace`, toward the package: gens records the value as its own and writes the package's
  value over the file's, or where the file lacks it.
- `--merge`, toward both, for an edited file gens writes whole: the edits stay, and gens merges
  what the package changes into the file from then on. Conflicts over values stay.

A merged file takes the package's changes on each sync, as git merges a branch. Where the package
changes lines the project edited, or lines next to them, the file is in conflict; `--merge` then
writes both versions into it between markers, the file's as `ours` and the package's as `theirs`,
and gens syncs again once the markers are gone. To merge, gens needs the text it last wrote: the
package's while that has not changed, or a version in git's history; with neither, it refuses.
`.gens/state.ncl` holds the text a file was last merged with, and `--replace` makes the file
gens's again.

A value the file already holds where the package declares the same one is not gens's either: gens
did not write it, so it neither updates nor removes it. `--adopt` takes over every such value
and writes nothing, the safe first step in a project that had its setup before gens; `--keep` and
`--replace` take them over too. `.gens/state.ncl` notes each value gens adopted, and `gens trace`
says "adopted by gens as the file held it" until gens first writes it. `--keep` resolves only what an
override reaches: a value a registry's package sets at one of its fields. A value `gens.ncl`
already sets is kept by changing it there, a deleted value has nothing to keep, a date has no
form in Nickel, and a value a package computes in its `outputs` or from the project's values, or
declares without a registry entry providing it, has no default to override; those stay conflicts
until changed by hand or replaced. A layout's refusal is no conflict over a value and neither flag
lifts it.

```console
$ gens sync
rustfmt.toml#max_width: conflict, edited to 120 since gens wrote it; the next sync would write 100, loqui default; --keep keeps it, --replace replaces it
```

A value a package computes from one of its fields, as `gens.freeze (std.record.values
github.rulesets)`, traces to that field, `computed from github.rulesets`: setting it in `gens.ncl`
changes the value, which `--keep` cannot write back through the computation.

A package may change what it declares at a path: a list of values into a list of tables, a table
or one value. gens takes out what it wrote there and writes what is declared now. Elements the
project added stay as long as it is a list, and keep it from becoming anything else until they
are moved by hand. An element the project edited or deleted conflicts only where the package
still declares it, and the conflict names that element, or the list when gens wrote it as one
value.

`gens trace` names the way out for each value:

```console
$ gens trace 'rustfmt.toml#max_width'
rustfmt.toml#max_width = 120
  edited since gens wrote it; the next sync would write 100
  default  100, loqui 613f0bb gens/rust/rustfmt.toml:2
  path     rustfmt.max_width, kept in sync
  to keep 120, run gens sync --keep; to write 100, run gens sync --replace
```

## Customizing

A package keeps its data under its own name and declares every value a default, so `gens.ncl`
customizes it at the same path with plain fields:

- a plain field replaces a value: `cargo.lints.clippy.todo = "warn"`;
- or adds one: `cargo.lints.clippy.print_stdout = "deny"`;
- or, in a list of tables the package marks `gens.Keyed "crate"`, a table by its key:
  `cargo-deny.bans.deny.redb.wrappers = ["store"]`;
- two packages that declare one value differently fail, naming both lines;
- a layout's options switch where values land: `layouts."Cargo.toml".lints = 'package` puts the
  lint table in every member's `[lints]` instead of `[workspace.lints]`.

A value marked `gens.Seed` in the package, like the toolchain channel, is written once and then
belongs to the project, so a bump in `rust-toolchain.toml` stays. Overriding it in `gens.ncl`
puts it back under management.

Two packages writing the same value is an error, and the sync names both.

`gens.ncl` merges a package whole. A field of one merged by itself, `& loqui.git.hk`, would lose its
name and leave out the rest, so gens refuses it and names the package to merge. Read as a value, as
in `let steps = loqui.git.hk.hooks in`, such a path stays legal.

`hk = loqui.git.hk` takes one package out of an entry, alone or merged with settings,
`loqui.git.hk & { gate = "strict" }`. The field may have another name, `hooks = loqui.git.hk`. Its
values trace to the registry as those of a merged entry do.

A setting nothing reads is an error too, as one at a path a package has since renamed. The sync
names each with its line, and the path it likely means where one package holds it:

```console
$ gens sync
error: gens.ncl sets values nothing reads:
  rust.lints.clippy.todo, set in gens.ncl:4: no package declares rust; did you mean cargo.lints.clippy.todo?
```

gens decides this by a setting's top-level field, since the records below one are open to names of
the project's own: a typo in `cargo.lnts` passes. A top-level field counts as read where a package
declares it, where `gens.ncl` names it in an expression or another Nickel file imports `gens.ncl`,
and where it is a package of the project's own, with `outputs`. Mark a field kept for another tool
`| not_exported`.

## Writing packages

A registry is a directory whose `gens.ncl` names it, the gens it needs, and the directory of
each entry a project merges, in literal data like `registries`:

```nickel
{
  name = "loqui",
  gens = "0.1",
  packages = { rust = "rust/gens", python = "python/gens" },
  registries.base = { git = "github:srnnkls/base", tag = "v2" },
}
```

Each entry's directory holds a `main.ncl`, a record of packages: `loqui.rust` is
`rust/gens/main.ncl`. A registry without `packages` names its entries in a root `main.ncl`
instead. `name` is the name `gens init` declares the registry by; a project's `registries` may
still import it by another. `gens` is the oldest gens the registry works with, as for a project;
an older one refuses it. `registries` are the registry's own, imported under its own names: `import base` in
the registry finds them, `import base` in the project does not. A `path` there is relative to the
registry and stays in its checkout. Every registry imports `gens` without declaring it. The
project's `gens.lock` pins every registry, its own and those registries import; a registry
`gens.ncl` declares serves every registry importing the same repository and directory. Registries
asking for one in different ranges of versions share the newest version in all of them; where there
is none, or they name different branches, tags or commits, they conflict until `gens.ncl` declares
it.

The same `gens.ncl` is a project's declaration once evaluated, so a registry's repository can
use its own packages: it imports itself by its own name, `let loqui = import loqui in { name =
"loqui", … } & loqui.python`, and a project importing the registry reads only the literal fields.

Each package's `main.ncl` declares its data and its `outputs`: per file, what goes into it, written
as for a single crate with default file names, mostly references to the data
(`"Cargo.toml" = { lints = cargo.lints }`). gens reads those references as written, so lineage
names `cargo.lints.clippy.todo`, not just the file. A package whose data is a file's whole content
writes itself, `outputs."rustfmt.toml" = rustfmt`: gens leaves the package's own `inputs`, what it
needs from other packages, and `outputs` out of every file. Plain data stays in its own format — the
rust package imports `lints.toml`, `rustfmt.toml` and `deny.toml` as they are. Every value is a
default the project can override, so a package declares its data through `gens.defaults`,
`cargo = gens.defaults { lints = import "lints.toml", … } & { outputs = { … } }`, and a marked
value beside it with `| default`; gens refuses a value at any other priority. A value the project
must set is declared by its contract alone beside `gens.defaults`, `module | String`; the project
sets it with a plain field, and a project leaving it out fails the sync. A value the project's
own files tell defaults to a fact, `module | String | default = gens.facts.go.module` from
`go.mod`, declared beside `gens.defaults` too, which would read it even where a project overrides
it. Facts are Nickel in the core library over `gens.files`, the text of each project file a
registry names literally, as `gens.files."go.mod"` or `std.record.get_or "VERSION" "0.0.0"
gens.files`; a file the project lacks is absent, and a
registry parses its own the same way. A value that depends on who sets up the project or when,
as a license's holder and year, is marked `gens.Init` and defaults to an expression over
`gens.host`, git's user, email and repository and the date: `holder | String | gens.Init |
default = gens.host.git.user`. `gens init` writes what it evaluates to into `gens.ncl` as
Nickel, an enum variant with its tag and data, as `--set` would; a sync never reads the host,
and fails on a marked value `gens.ncl` leaves out. A value the host cannot fill, as a repository
without a remote, fails a `gens init` that asks nothing, saying how to set it; one also marked
`| optional` stays absent instead: init warns, and every output and sync leaves it out.
`gens init --refresh license.year` fills one again; a seeded file the project edited keeps its
text.

A list of plain values, as `["a", "b"]`, is written value by value beside the project's own. A
list of tables has nothing to tell them apart by, so a package declares it as a record and names the
field that does: with `cargo-deny.bans.deny | gens.Keyed "crate" | optional`, the table
`bans.deny.redb` goes into the file's `[[bans.deny]]` with `crate = "redb"`. Records merge where
lists replace each other, so a project adds a table or overrides a value in one with plain fields.
gens owns, traces and removes each field of a table on its own, addressed as
`deny.toml#bans.deny[crate="redb"].wrappers`, and the table by its key as
`deny.toml#bans.deny[crate="redb"]`. A field the project adds in the file stays the project's, and
the table stays with it. The mark goes beside `gens.defaults`, after any other contract
on the field. A field of such a table may be a keyed list too, as a pre-commit repository's hooks:
marked in every table, `repos | { _ | { hooks | gens.Keyed "id" | optional, .. } } | gens.Keyed
"repo"`, it is owned table by table in turn, as `repos[repo="…"].hooks[id="lint"].args`. Several
packages may write one table, each field from one of them, and the table goes with the last that
declares it. A list whose order matters, as a workflow's steps, is owned whole and as written
through `gens.freeze`.

A file only gens writes is data too, when gens can parse it: `".config/mise/conf.d/loqui.toml" =
{ tools.hk = "1.2.0" }` keeps lineage per value and lets a project override one, and a file gens
created goes once nothing it wrote is left in it. Text writes a file whole, for formats gens
cannot edit, like Pkl: `".loqui/hk/rust.pkl" = import "hk.pkl" as 'Text`. gens owns the whole
text and reports and retracts it like a value: it creates the file, replaces it while it holds
what gens wrote, conflicts once someone edits it, unless it [merges](#conflicts) the edits, and
removes it when no package writes it.
`gens trace .loqui/hk/rust.pkl` names its source. A template stays a file in its own format,
with Nickel interpolations where values go, `python = "%{python}"`, and imports as a function of
those values: `".loqui/hk/python.pkl" = (import "python.pkl" as 'Template) { python = "3.13" }`.
Its type comes from the holes: a value interpolated bare is a `String`, one a hole annotates,
`%{(port | Number)}`, takes that type, and a value the caller leaves out breaks the contract.
`| gens.Seed` on a file's output makes the file a scaffold: gens creates it, keeps it on the
seed and removes it with its output while it holds what gens wrote, and leaves it to the
project from the first edit.
`| gens.Executable` on it makes the file executable: gens sets the execute bits wherever the file
is readable, and sets them again on a sync while the file is its own. Only a file written whole
takes the mark.

Where a file's place depends on the project, a layout in [`core/layouts`](core/layouts) owns it and
places what every package writes there by the project's facts, read in Nickel: in a Cargo
workspace, whose members, and the members building a binary, `gens.facts.cargo` finds as Cargo
does from `gens.glob."**/Cargo.toml"`
(the texts of the project's files a literal pattern matches, skipping what its ignore files ignore
and nested repositories other than its submodules) and `gens.paths."**/src/main.rs"` (the same
walk's paths, without reading the files), `[lints]` and
`[package]` move into the root's `[workspace]` and every member inherits them; a project using
`.rustfmt.toml` keeps that name. A member with lints of its own conflicts instead, since Cargo
refuses them beside inherited ones. [`core/README.md`](core/README.md) covers the library and
the naming rules packages follow.

## Editors

`gens lsp` is a language server over stdin and stdout. In a file gens writes, hover shows the
value's trace, as `gens trace` prints it, in markdown with links to each file and line; go to
definition opens where the value that won is written, the package's data or Nickel, or the
override in `gens.ncl`, and go to declaration opens the registry's default. In a Nickel file of
the project or of a registry, hover traces what gens writes from the value there, or from the
default the project overrides there. Errors evaluating
the project show as you type, with the open Nickel files read as the editor holds them: in each
file they point at, and atop `gens.ncl` when none of those is `gens.ncl` or open. A layout refusal
shows at the value refused, and a setting nothing reads at its path. The parse and type errors of
`gens.ncl` and of open files are nls's to report; gens's diagnostics carry the source `gens`, nls's
the source `nickel`.

Hover in a written file reads the file as the editor holds it, unsaved text too, and
`.gens/state.ncl` as the last sync left it. Everything else evaluates the project as
`gens sync --check` does, from the store alone: every git registry needs a pin and a fetched
checkout, and the server never writes `gens.lock` or fetches.

The server runs beside each format's own, in the files below a directory holding
`.gens/state.ncl`. In Emacs, as an lsp-mode add-on, which joins the buffers lsp-mode runs in:

```elisp
(lsp-register-client
 (make-lsp-client
  :new-connection (lsp-stdio-connection '("gens" "lsp"))
  :activation-fn (lambda (file _mode)
                   (and file (locate-dominating-file file ".gens/state.ncl")))
  :add-on? t
  :server-id 'gens))
```

### Nickel's language server

nls, Nickel's language server, serves completion, types, definitions and parse and type errors in
`gens.ncl` and the registry files it reaches, once it knows how gens resolves their imports. gens
tells it as a package driver: `gens sync`, `gens init` and `gens lsp` register gens, once per
machine, in the drivers directory of Nickel's data directory, and nls then runs `gens resolve FILE`
for a file under a directory holding a `gens.ncl`. Projects hold no file for it.

`gens resolve` resolves the imports of the file's project to package roots, offline, and prints
them as JSON with the files whose change makes them stale, which nls watches. What gens generates is
written to disk first, so a definition into it opens a file: a registry's index into its checkout in
the store; the `files`, `glob`, `paths`, `host` and `min_version` packages the core library imports into the project's
directory in gens's cache. A project gens cannot resolve now, as one whose `gens.ncl` does not
parse or whose registries are not fetched, answers the packages it last resolved to that remain on
disk, so nls keeps finding its imports while gens reports the error. A file in the store belongs to
the project whose imports reached it. nls's own evaluation stays off in the project: gens evaluates `gens.ncl`
otherwise than a plain Nickel evaluation does, and gens lsp reports its errors. This needs nls from
`srnnkls/nickel`, which runs package drivers.

## Development

```sh
mise run test
```

`test` runs every `test:*` task: `test:cargo` runs the Cargo tests, and `test:scrut` the
[scrut](https://github.com/facebookincubator/scrut) suite in [`tests/scrut`](tests/scrut): one
project walking from a single crate to a workspace, with every command's output on the page.
Its projects are real files in `tests/scrut/fixtures`, which a document copies with `load`.
