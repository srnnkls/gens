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

`| force` replaces a registry value, a plain field adds one.

```scrut
$ declare_setup '  rust.lints.clippy.todo | force = "warn",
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

A plain field that differs from the registry is refused, naming both values.

```scrut
$ declare_setup '  rust.lints.clippy.todo = "warn",' && gens_sync
error: error: non mergeable terms
   ┌─ <REGISTRY>/loqui/packages/rust/lints.toml:14:8
   │
14 │ todo = "deny"
   │        ^^^^^^ cannot merge this expression
   │
   ┌─ <ROOT>/project/gens.ncl:5:28
   │  
 2 │ ╭ { registries.loqui.git = "https://github.com/srnnkls/loqui" }
 3 │ │ & loqui.rust
 4 │ │ & {
 5 │ │   rust.lints.clippy.todo = "warn",
   │ │                            ^^^^^^ with this expression
 6 │ │ }
   │ ╰─' originally merged here
   │  
   = Merge operands have the same merge priority but they can't be combined.
   = Both values are of type String but they aren't equal.
   = String values can only be merged if they are equal


[1]
```

A seeded value is the project's once written: a bump in the file stays.

```scrut
$ declare_setup '  rust.lints.clippy.todo | force = "warn",
>   rust.lints.clippy.print_stdout = "deny",' && cp "$project/rust-toolchain.toml" "$PWD/toolchain.keep" && sed -i.bak 's/^channel = .*/channel = "1.100.2"/' "$project/rust-toolchain.toml" && rm "$project/rust-toolchain.toml.bak" && gens_sync && grep '^channel' "$project/rust-toolchain.toml"
channel = "1.100.2"
```

```scrut
$ mv "$PWD/toolchain.keep" "$project/rust-toolchain.toml"
```

Set in `gens.ncl` instead, the value is kept in sync like every other override.

```scrut
$ declare_setup '  rust.lints.clippy.todo | force = "warn",
>   rust.lints.clippy.print_stdout = "deny",
>   rust.toolchain.channel | force = "1.101.0",' && gens_sync && grep '^channel' "$project/rust-toolchain.toml"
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
$ declare_setup '  rust.lints.clippy.todo | force = "warn",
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
