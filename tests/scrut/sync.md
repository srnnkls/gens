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
Cargo.toml#lints.clippy.todo ← rust/lints (as written)
rustfmt.toml#max_width ← rust/format (as written)
```

## The user edits a managed value

`explain` reports the edit and `sync` refuses to overwrite it.

```scrut
$ cp "$project/rustfmt.toml" "$PWD/rustfmt.keep" && sed -i.bak 's/^max_width = 100/max_width = 120/' "$project/rustfmt.toml" && rm "$project/rustfmt.toml.bak"
```

```scrut
$ gens_explain 'rustfmt.toml#max_width'
rustfmt.toml#max_width ← rust/format (edited since written)
```

```scrut
$ gens_sync
rustfmt.toml#max_width: conflict, edited since written ← rust/format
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
Cargo.toml#lints.clippy.print_stdout: created ← rust/lints, set in gens.ncl
Cargo.toml#lints.clippy.todo: replaced ← rust/lints, set in gens.ncl
```

```scrut
$ grep -E '^(todo|print_stdout)' "$project/Cargo.toml"
todo = "warn"
print_stdout = "deny"
```

`explain` tells the project's values from the registry's.

```scrut
$ gens_explain 'Cargo.toml#lints.clippy.todo' && gens_explain 'Cargo.toml#lints.clippy.unwrap_used'
Cargo.toml#lints.clippy.todo ← rust/lints, set in gens.ncl (as written)
Cargo.toml#lints.clippy.unwrap_used ← rust/lints (as written)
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
   ┌─ <ROOT>/project/gens.ncl:3:28
   │  
 2 │ ╭ loqui.rust & {
 3 │ │   rust.lints.clippy.todo = "warn",
   │ │                            ^^^^^^ with this expression
 4 │ │ }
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
rust-toolchain.toml#toolchain.channel: replaced ← rust/toolchain, set in gens.ncl
channel = "1.101.0"
```

## Two packages write the same value

The sync is refused, naming both packages.

```scrut
$ mkdir -p "$PWD/extra/extra" && echo '{ other = { values.width = { "rustfmt.toml" = { max_width = 80 } } } }' >"$PWD/extra/extra/gens.ncl"
```

```scrut
$ printf 'let loqui = import "loqui/gens.ncl" in\nloqui.rust & (import "extra/gens.ncl")\n' >"$project/gens.ncl"
```

```scrut
$ gens_sync --registry "$PWD/extra"
error: rustfmt.toml#max_width: written by rust/format and by other/width as max_width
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

With `rust.options.lints = 'package`, each member holds the table and the root keeps no
`[workspace.lints]` table, not even an empty one.

```scrut
$ declare_setup "  rust.options.lints = 'package," && gens_sync | outcomes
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
crates/beta/Cargo.toml#lints.workspace: removed ← rust/lints
crates/beta/Cargo.toml#package.edition: removed ← rust/package
crates/beta/Cargo.toml#package.rust-version: removed ← rust/package
[package]
name = "beta"
version = "0.1.0"
```

## A project using `.rustfmt.toml` keeps that name

```scrut
$ dotted="$PWD/dotted" && mkdir -p "$dotted" && printf '[package]\nname = "dotted"\nversion = "0.1.0"\n' >"$dotted/Cargo.toml" && echo 'edition = "2024"' >"$dotted/.rustfmt.toml" && cp "$project/gens.ncl" "$dotted/"
```

```scrut
$ run gens sync "$dotted" --registry "$registry" >/dev/null; ls -A "$dotted"; grep '^max_width' "$dotted/.rustfmt.toml"
.gens
.rustfmt.toml
Cargo.toml
deny.toml
gens.ncl
rust-toolchain.toml
max_width = 100
```

## A package from no registry entry

A package the project writes itself has no registry entry to compare with; its lineage says so.

```scrut
$ loose="$PWD/loose" && mkdir -p "$loose" && printf '[package]\nname = "loose"\nversion = "0.1.0"\n' >"$loose/Cargo.toml" && printf 'let loqui = import "loqui/gens.ncl" in\nloqui.rust & { local = { values.tabs = { "rustfmt.toml" = { hard_tabs = false } } } }\n' >"$loose/gens.ncl"
```

```scrut
$ run gens sync "$loose" --registry "$registry" | grep hard_tabs; run gens explain "$loose" 'rustfmt.toml#hard_tabs'
rustfmt.toml#hard_tabs: created ← local/tabs, from no registry entry
rustfmt.toml#hard_tabs ← local/tabs, from no registry entry (as written)
```
