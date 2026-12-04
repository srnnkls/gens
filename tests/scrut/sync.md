# gens sync

One project walks from a single crate to a workspace. Its `gens.ncl` merges the loqui
registry's rust package and customizes it; each sync keeps the declared files aligned and
leaves the user's own content alone.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

## A single crate

The lint table lands in `[lints]`; the user's comment and dependency stay.

```scrut
$ cat >"$project/Cargo.toml" <<'TOML'
> # The user's own manifest.
> [package]
> name = "demo"
> version = "0.1.0"
> 
> [dependencies]
> serde = "1" # pinned by the user
> TOML
```

```scrut
$ declare_setup "" && gens_sync | outcomes
  23 Cargo.toml created
  10 deny.toml created
   3 rust-toolchain.toml created
   4 rustfmt.toml created
```

```scrut
$ grep -E '^(# The user|\[lints|serde|todo)' "$project/Cargo.toml"; grep '^max_width' "$project/rustfmt.toml"
# The user's own manifest.
serde = "1" # pinned by the user
[lints]
[lints.clippy]
todo = "deny"
[lints.clippy.pedantic]
[lints.rust]
max_width = 100
```

A second sync with `--check` finds nothing to do, and `explain` names each value's origin.

```scrut
$ gens_sync --check
```

```scrut
$ gens_explain 'Cargo.toml#lints.clippy.todo' && gens_explain 'rustfmt.toml#max_width'
Cargo.toml#lints.clippy.todo ← rust.lints.clippy.todo @ loqui (as written)
rustfmt.toml#max_width ← rust.format.max_width @ loqui (as written)
```

## The user edits a managed value

`explain` reports the edit and `sync` refuses to overwrite it.

```scrut
$ cp "$project/rustfmt.toml" "$PWD/rustfmt.keep" && sed -i.bak 's/^max_width = 100/max_width = 120/' "$project/rustfmt.toml" && rm "$project/rustfmt.toml.bak"
```

```scrut
$ gens_explain 'rustfmt.toml#max_width'
rustfmt.toml#max_width ← rust.format.max_width @ loqui (edited since written)
```

```scrut
$ gens_sync
rustfmt.toml#max_width: conflict, edited since written ← rust.format.max_width @ loqui
[1]
```

```scrut
$ mv "$PWD/rustfmt.keep" "$project/rustfmt.toml"
```

## The project customizes the package

A registry declares every value a default: a plain field replaces one, or adds one.

```scrut
$ declare_setup '  rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",' && gens_sync
Cargo.toml#lints.clippy.print_stdout: created ← rust.lints.clippy.print_stdout @ loqui, set in gens.ncl
Cargo.toml#lints.clippy.todo: replaced ← rust.lints.clippy.todo @ loqui, set in gens.ncl
```

```scrut
$ grep -E '^(todo|print_stdout)' "$project/Cargo.toml"
todo = "warn"
print_stdout = "deny"
```

`explain` tells the project's values from the registry's.

```scrut
$ gens_explain 'Cargo.toml#lints.clippy.todo' && gens_explain 'Cargo.toml#lints.clippy.unwrap_used'
Cargo.toml#lints.clippy.todo ← rust.lints.clippy.todo @ loqui, set in gens.ncl (as written)
Cargo.toml#lints.clippy.unwrap_used ← rust.lints.clippy.unwrap_used @ loqui (as written)
```

A seeded value is the project's once written: a bump in the file stays.

```scrut
$ declare_setup '  rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",' && cp "$project/rust-toolchain.toml" "$PWD/toolchain.keep" && sed -i.bak 's/^channel = .*/channel = "1.100.2"/' "$project/rust-toolchain.toml" && rm "$project/rust-toolchain.toml.bak" && gens_sync && grep '^channel' "$project/rust-toolchain.toml"
channel = "1.100.2"
```

```scrut
$ mv "$PWD/toolchain.keep" "$project/rust-toolchain.toml"
```

Set in `gens.ncl` instead, the value is kept in sync like every other override.

```scrut
$ declare_setup '  rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",
>   rust.toolchain.channel = "1.101.0",' && gens_sync && grep '^channel' "$project/rust-toolchain.toml"
rust-toolchain.toml#toolchain.channel: replaced ← rust.toolchain.channel @ loqui, set in gens.ncl
channel = "1.101.0"
```

## Two packages write the same value

The sync is refused, naming both packages.

```scrut
$ mkdir -p "$PWD/extra" && echo '{ width = { other = { outputs = { "rustfmt.toml" = { max_width = 80 } } } } }' >"$PWD/extra/main.ncl"
```

```scrut
$ printf 'let loqui = import loqui in\nlet extra = import extra in\n{ registries = { loqui.git = "https://github.com/srnnkls/loqui", extra.path = "../extra" } }\n& loqui.rust\n& extra.width\n' >"$project/gens.ncl"
```

```scrut
$ gens_sync
error: rustfmt.toml#max_width: written by rust.format.max_width and by other.outputs."rustfmt.toml".max_width as max_width
[1]
```

## Where registries come from

`registries` is read before anything is imported, so it holds literal data only.

```scrut
$ printf 'let branch = "main" in\nlet loqui = import loqui in\n{ registries.loqui = { git = "https://github.com/srnnkls/loqui", branch = branch } }\n& loqui.rust\n' >"$project/gens.ncl" && gens_sync
error: `registries.loqui.branch` holds literal data only
[1]
```

A directory given on the command line stands in for a registry `gens.ncl` declares, and only
for one.

```scrut
$ declare_setup "" && gens_sync --registry other="$registry/loqui"
error: --registry other: gens.ncl declares no registry other
[1]
```

## The crate grows into a workspace

The table moves to `[workspace.lints]` and every crate inherits it.

```scrut
$ declare_setup '  rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",' && printf '\n[workspace]\nmembers = ["crates/*"]\n' >>"$project/Cargo.toml" && add_crate crates/alpha && add_crate crates/beta
```

```scrut
$ gens_sync | outcomes
  24 Cargo.toml created
  20 Cargo.toml removed
   2 Cargo.toml replaced
   3 crates/alpha/Cargo.toml created
   3 crates/beta/Cargo.toml created
```

```scrut
$ cd "$project" && grep -c '^workspace = true' Cargo.toml crates/alpha/Cargo.toml crates/beta/Cargo.toml; cd - >/dev/null && gens_sync --check
Cargo.toml:1
crates/alpha/Cargo.toml:3
crates/beta/Cargo.toml:3
```

## Per-package lints

With `kinds.cargo.lints = 'package`, each member holds the table and the root keeps no
`[workspace.lints]` table, not even an empty one.

```scrut
$ declare_setup "  kinds.cargo.lints = 'package," && gens_sync | outcomes
  19 Cargo.toml created
  21 Cargo.toml removed
  19 crates/alpha/Cargo.toml created
   1 crates/alpha/Cargo.toml removed
  19 crates/beta/Cargo.toml created
   1 crates/beta/Cargo.toml removed
```

```scrut
$ cd "$project" && grep -E '^\[(workspace\.)?lints' Cargo.toml crates/alpha/Cargo.toml; cd - >/dev/null
Cargo.toml:[lints]
Cargo.toml:[lints.clippy]
Cargo.toml:[lints.clippy.pedantic]
Cargo.toml:[lints.rust]
crates/alpha/Cargo.toml:[lints]
crates/alpha/Cargo.toml:[lints.clippy]
crates/alpha/Cargo.toml:[lints.clippy.pedantic]
crates/alpha/Cargo.toml:[lints.rust]
```

## A member leaves the workspace

What gens wrote into the excluded crate is removed.

```scrut
$ declare_setup "" && gens_sync >/dev/null && sed -i.bak 's|^members = \["crates/\*"\]|&\nexclude = ["crates/beta"]|' "$project/Cargo.toml" && rm "$project/Cargo.toml.bak"
```

```scrut
$ gens_sync && cat "$project/crates/beta/Cargo.toml"
crates/beta/Cargo.toml#lints.workspace: removed ← rust.lints @ loqui
crates/beta/Cargo.toml#package.edition: removed ← rust.package.edition @ loqui
crates/beta/Cargo.toml#package.rust-version: removed ← rust.package.rust-version @ loqui
[package]
name = "beta"
version = "0.1.0"
```

## A member with lints of its own

Cargo refuses inherited lints beside a member's own, so the sync conflicts until the member's
lints move out; `--adopt` does not take them over.

```scrut
$ cp "$project/crates/alpha/Cargo.toml" "$PWD/alpha.keep" && printf '\n[lints.clippy]\nprint_stdout = "deny"\n' >>"$project/crates/alpha/Cargo.toml" && gens_sync && gens_sync --adopt
crates/alpha/Cargo.toml#lints.workspace: conflict, the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect] ← rust.lints @ loqui
[1]
```

```scrut
$ mv "$PWD/alpha.keep" "$project/crates/alpha/Cargo.toml" && gens_sync --check
```

## A project using `.rustfmt.toml` keeps that name

```scrut
$ dotted="$PWD/dotted" && mkdir -p "$dotted" && printf '[package]\nname = "dotted"\nversion = "0.1.0"\n' >"$dotted/Cargo.toml" && echo 'edition = "2024"' >"$dotted/.rustfmt.toml" && cp "$project/gens.ncl" "$dotted/"
```

```scrut
$ run gens sync "$dotted" --registry loqui="$registry/loqui" >/dev/null; ls -A "$dotted"; grep '^max_width' "$dotted/.rustfmt.toml"
.gens
.rustfmt.toml
Cargo.toml
deny.toml
gens.lock
gens.ncl
rust-toolchain.toml
max_width = 100
```

## A package from no registry entry

A package the project writes itself has no registry entry to compare with; its lineage says so.

```scrut
$ loose="$PWD/loose" && mkdir -p "$loose" && printf '[package]\nname = "loose"\nversion = "0.1.0"\n' >"$loose/Cargo.toml" && printf 'let loqui = import loqui in\n{ registries.loqui.git = "https://github.com/srnnkls/loqui" }\n& loqui.rust\n& { local = { outputs = { "rustfmt.toml" = { hard_tabs = false } } } }\n' >"$loose/gens.ncl"
```

```scrut
$ run gens sync "$loose" --registry loqui="$registry/loqui" | grep hard_tabs; run gens explain "$loose" 'rustfmt.toml#hard_tabs'
rustfmt.toml#hard_tabs: created ← local.outputs."rustfmt.toml".hard_tabs, from no registry entry
rustfmt.toml#hard_tabs ← local.outputs."rustfmt.toml".hard_tabs, from no registry entry (as written)
```

## Files written whole

A string writes its file whole, as text: gens owns all of it, a file in any format, and reports
and retracts it like a value. `import "…" as 'Text` reads one from the registry. A record still
writes values, into a file of their own too, and a file gens created goes once nothing gens
wrote is left in it. A file marked `gens.Seed` is written once and then belongs to the project.

```scrut
$ common="$PWD/common" && whole="$PWD/whole" && mkdir -p "$common" "$whole" && printf 'amends "package://example/hk@1#/Config.pkl"\n' >"$common/hk.pkl" && printf '{ common = import "common.ncl" }\n' >"$common/main.ncl" && cat >"$common/common.ncl" <<'NCL'
> let gens = import gens in
> {
>   common.outputs = {
>     ".loqui/hk/common.pkl" = import "hk.pkl" as 'Text,
>     ".config/mise/conf.d/loqui.toml" = { tools = { hk = "1.2.0", pkl = "0.28.0" } },
>     "NOTES.md" | gens.Seed = "Notes for this project.\n",
>   },
> }
> NCL
```

```scrut
$ printf 'let common = import common in\n{ registries.common.path = "../common" }\n& common.common\n' >"$whole/gens.ncl" && run gens sync "$whole" && cat "$whole/.loqui/hk/common.pkl" "$whole/.config/mise/conf.d/loqui.toml" && run gens sync "$whole" --check
.config/mise/conf.d/loqui.toml#tools.hk: created ← common.outputs.".config/mise/conf.d/loqui.toml".tools.hk @ common
.config/mise/conf.d/loqui.toml#tools.pkl: created ← common.outputs.".config/mise/conf.d/loqui.toml".tools.pkl @ common
.loqui/hk/common.pkl: created ← import "hk.pkl" as 'Text @ common
NOTES.md: created ← common.outputs."NOTES.md" @ common
amends "package://example/hk@1#/Config.pkl"
[tools]
hk = "1.2.0"
pkl = "0.28.0"
```

```scrut
$ run gens explain "$whole" .loqui/hk/common.pkl
.loqui/hk/common.pkl ← import "hk.pkl" as 'Text @ common (as written)
```

An edited file conflicts; an edited seeded file is the project's.

```scrut
$ echo '// mine' >>"$whole/.loqui/hk/common.pkl" && echo 'More notes.' >>"$whole/NOTES.md" && run gens sync "$whole"
.loqui/hk/common.pkl: conflict, edited since written ← import "hk.pkl" as 'Text @ common
[1]
```

```scrut
$ cp "$common/hk.pkl" "$whole/.loqui/hk/common.pkl" && run gens sync "$whole" --check
```

Dropping the package removes what it wrote and releases the seeded file.

```scrut
$ printf '{}\n' >"$whole/gens.ncl" && run gens sync "$whole" && ls -A "$whole"
.config/mise/conf.d/loqui.toml#tools.hk: removed ← common.outputs.".config/mise/conf.d/loqui.toml".tools.hk @ common
.config/mise/conf.d/loqui.toml#tools.pkl: removed ← common.outputs.".config/mise/conf.d/loqui.toml".tools.pkl @ common
.loqui/hk/common.pkl: removed ← import "hk.pkl" as 'Text @ common
NOTES.md: released ← common.outputs."NOTES.md" @ common
.gens
NOTES.md
gens.lock
gens.ncl
```

A file gens did not write conflicts until `--adopt` takes it over.

```scrut
$ printf 'let common = import common in\n{ registries.common.path = "../common" }\n& common.common\n' >"$whole/gens.ncl" && mkdir -p "$whole/.loqui/hk" && echo 'amends "old.pkl"' >"$whole/.loqui/hk/common.pkl" && run gens sync "$whole" | grep common.pkl
.loqui/hk/common.pkl: conflict, set outside gens; --adopt takes it over ← import "hk.pkl" as 'Text @ common
```

```scrut
$ run gens sync "$whole" --adopt | grep common.pkl
.loqui/hk/common.pkl: replaced ← import "hk.pkl" as 'Text @ common
```

A template is a file in its own format with Nickel interpolations, `import "…" as 'Template`: a
function of the values its interpolations name, which returns the text. A value the caller leaves
out breaks the template's contract.

```scrut
$ printf 'amends "package://example/hk@1#/Config.pkl"\npython = "%%{python}"\n' >"$common/python.pkl" && printf '{ templated = { outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as '"'"'Template) { python = "3.13" } } } }\n' >"$common/templated.ncl" && printf '{ templated = import "templated.ncl" }\n' >"$common/main.ncl" && printf 'let common = import common in\n{ registries.common.path = "../common" }\n& common.templated\n' >"$whole/gens.ncl" && run gens sync "$whole" | grep python && cat "$whole/.loqui/hk/python.pkl"
.loqui/hk/python.pkl: created ← (import "python.pkl" as 'Template) { python = "3.13" } @ common
amends "package://example/hk@1#/Config.pkl"
python = "3.13"
```

```scrut
$ printf '{ templated = { outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as '"'"'Template) {} } } }\n' >"$common/templated.ncl" && run gens sync "$whole" 2>&1 | head -2
error: contract broken by the caller
       missing field `python`
```

A record marked `gens.Seed` seeds every value in it.

```scrut
$ printf 'let gens = import gens in\n{ seeded = { outputs = { "seed.toml" | gens.Seed = { a = 1 } } } }\n' >"$whole/gens.ncl" && run gens sync "$whole" | grep seed && sed -i.bak 's/^a = 1/a = 2/' "$whole/seed.toml" && rm "$whole/seed.toml.bak" && run gens sync "$whole" --check
seed.toml#a: created ← seeded.outputs."seed.toml".a, from no registry entry
```

A file a kind owns takes values, a record of values needs a format gens edits, and a file written
whole has one writer.

```scrut
$ printf '{ text = { outputs = { "rustfmt.toml" = "max_width = 80" } } }\n' >"$whole/gens.ncl" && run gens sync "$whole"
error: text: rustfmt.toml belongs to a kind, which places values into it; its output is a record
[1]
```

```scrut
$ printf '{ text = { outputs = { "notes.txt" = { line = "x" } } } }\n' >"$whole/gens.ncl" && run gens sync "$whole"
error: notes.txt: gens writes values into TOML, JSON and YAML; any other file is written whole, as text
[1]
```

```scrut
$ printf '{ one = { outputs = { "notes.txt" = "a" } }, two = { outputs = { "notes.txt" = "b" } } }\n' >"$whole/gens.ncl" && run gens sync "$whole"
error: notes.txt: written by two.outputs."notes.txt" and by one.outputs."notes.txt"; a file written whole has one writer
[1]
```

## A registry's packages declare defaults

Every value a registry's package declares is a default, so a project overrides it with a plain
field. A package value at any other priority is refused, naming it; `outputs` only routes values.

```scrut
$ strict="$PWD/strict" && own="$PWD/own" && mkdir -p "$strict" "$own" && printf '{ strict = import "strict.ncl" }\n' >"$strict/main.ncl" && printf '{ strict = { data.name = "x", data.size = 1, outputs = { "strict.toml" = { name = strict.data.name } } } }\n' >"$strict/strict.ncl" && printf 'let strict = import strict in\n{ registries.strict.path = "../strict" }\n& strict.strict\n' >"$own/gens.ncl" && run gens sync "$own"
error: registry strict: strict.data.name and 1 more value are not `| default`; a package declares every value a default, data through `gens.defaults`, so a project overrides one with a plain field
[1]
```

`gens.defaults` makes every value in a record a default; a plain field in `gens.ncl` overrides one.

```scrut
$ printf 'let gens = import gens in\n{ strict = gens.defaults { data = { name = "x", size = 1 } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }\n' >"$strict/strict.ncl" && run gens sync "$own" && printf 'let strict = import strict in\n{ registries.strict.path = "../strict" }\n& strict.strict\n& { strict.data.name = "y" }\n' >"$own/gens.ncl" && run gens sync "$own" && cat "$own/strict.toml"
strict.toml#name: created ← strict.data.name @ strict
strict.toml#name: replaced ← strict.data.name @ strict, set in gens.ncl
name = "y"
```

`gens.defaults` rebuilds a record's fields, which drops their annotations: a marked field inside
it is refused, and goes beside it instead.

```scrut
$ printf 'let gens = import gens in\n{ strict = gens.defaults { data = { name | gens.Seed = "x" } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }\n' >"$strict/strict.ncl" && run gens sync "$own"
error: registry strict: strict.ncl: `gens.defaults` would drop the annotations on data.name; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ printf 'let gens = import gens in\n{ strict = { data.name | gens.Seed | default = "x" } & { outputs = { "strict.toml" = { name = strict.data.name } } } }\n' >"$strict/strict.ncl" && run gens sync "$own" --check
```

## A git registry

A git registry is fetched into a store every project shares, one read-only directory per
commit under the user's cache, and pinned to its commit in `gens.lock`. The project keeps only
the lock and `.gens/state.ncl`. gens's core library is a git registry too, `dir = "core"` in the
gens repository at the running gens's tag, pinned like any other.

```scrut
$ loqui_repo && fetched="$PWD/fetched" && mkdir -p "$fetched" && printf '[package]\nname = "fetched"\nversion = "0.1.0"\n' >"$fetched/Cargo.toml" && printf 'let loqui = import loqui in\n{ registries.loqui.git = "%s" }\n& loqui.rust\n' "$loqui_git" >"$fetched/gens.ncl"
```

```scrut
$ run gens sync "$fetched" | outcomes; ls -A "$fetched/.gens"; ls "$XDG_CACHE_HOME/gens/sources" | head_commit | normalize | sort; head_commit <"$fetched/gens.lock" | normalize
  23 Cargo.toml created
  10 deny.toml created
   3 rust-toolchain.toml created
   4 rustfmt.toml created
state.ncl
<core>
<head>
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    gens = {
      git = "<ROOT>/gens-git",
      tag = "v0.1.0",
      dir = "core",
      commit = "<core>",
    },
    loqui = {
      git = "<ROOT>/loqui-git",
      commit = "<head>",
    },
  },
}
```

A sync keeps the pin when the registry moves on; `update` moves it, and the next sync writes
what changed.

```scrut
$ sed -i.bak 's/lto = "thin"/lto = "fat"/' "$loqui_git/packages/rust/main.ncl" && rm "$loqui_git/packages/rust/main.ncl.bak" && git -C "$loqui_git" add packages && git -C "$loqui_git" commit -qm "fat lto" && run gens sync "$fetched"
```

```scrut
$ run gens update "$fetched" | commits; run gens sync "$fetched" | head_commit
gens: <core> is current
loqui: <commit> → <commit>
Cargo.toml#profile.release.lto: replaced ← rust.release.lto @ loqui <head>
```

`explain` names the commit a value was written from.

```scrut
$ run gens explain "$fetched" 'Cargo.toml#profile.release.lto' | head_commit
Cargo.toml#profile.release.lto ← rust.release.lto @ loqui <head> (as written)
```

A check needs every git registry pinned.

```scrut
$ mv "$fetched/gens.lock" "$PWD/gens.lock.keep" && run gens sync "$fetched" --check; status=$?; mv "$PWD/gens.lock.keep" "$fetched/gens.lock"; (exit "$status")
error: registry gens is not pinned in gens.lock; a sync pins it
[1]
```

## A registry's own registries

A registry's manifest, `manifest.ncl` next to its `main.ncl`, declares the registries it imports
under names of its own, in every file of the registry, and the oldest gens it works with. A
`path` there is relative to the registry.

```scrut
$ extra="$PWD/extra" && mkdir -p "$extra/base" "$PWD/nested" && printf '{ registries.base.path = "base", gens = "0.1" }\n' >"$extra/manifest.ncl" && printf '{ tool = import "tool.ncl" }\n' >"$extra/main.ncl" && printf 'let base = import base in\n{ tool = { outputs = { "rustfmt.toml" = base.format } } }\n' >"$extra/tool.ncl" && printf '{ format = { max_width = 90 } }\n' >"$extra/base/main.ncl" && printf 'let extra = import extra in\n{ registries.extra.path = "../extra" }\n& extra.tool\n' >"$PWD/nested/gens.ncl"
```

```scrut
$ run gens sync "$PWD/nested"; cat "$PWD/nested/rustfmt.toml"
rustfmt.toml#max_width: created ← base.format.max_width @ extra
max_width = 90
```

A registry needing a newer gens is refused, and so is one declaring gens's core library, `gens`, itself.

```scrut
$ printf '{ gens = "99.0" }\n' >"$extra/manifest.ncl" && run gens sync "$PWD/nested"
error: registry extra needs gens 99.0 or newer; this is gens 0.1.0
[1]
```

```scrut
$ printf '{ registries.gens.path = "base" }\n' >"$extra/manifest.ncl" && run gens sync "$PWD/nested"
error: registry extra: `gens` is gens's core library, which every registry imports; a manifest names the gens it needs as `gens = "0.1"`
[1]
```
