---
shell: tests/scrut/fixture
---

# gens sync

One project walks from a single crate to a workspace. Its `gens.ncl` merges the loqui
registry's rust package and customizes it; each sync keeps the declared files aligned and
leaves the user's own content alone.

## A single crate

The lint table lands in `[lints]`; the user's comment and dependency stay.

```scrut
$ cat > "$project/Cargo.toml" <<'TOML'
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
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> NCL
```

The sync writes some forty values; counted per file and outcome:

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c | sed 's/^ *//'
23 Cargo.toml created
10 deny.toml created
3 rust-toolchain.toml created
4 rustfmt.toml created
```

```scrut
$ grep -E '^(# The user|\[lints|serde|todo)' "$project/Cargo.toml"
# The user's own manifest.
serde = "1" # pinned by the user
[lints.clippy]
todo = "deny"
[lints.clippy.pedantic]
[lints.rust]
```

```scrut
$ grep '^max_width' "$project/rustfmt.toml"
max_width = 100
```

A second sync with `--check` finds nothing to do, and `trace` names each value's default and where the registry writes it.

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --check
```

```scrut
$ gens -C "$project" trace 'Cargo.toml#lints.clippy.todo' --registry loqui="$registry/loqui"
Cargo.toml#lints.clippy.todo = "deny"
  as gens wrote it
  default  "deny", loqui packages/rust/lints.toml:14
  path     rust.lints.clippy.todo, kept in sync
```

```scrut
$ gens -C "$project" trace 'rustfmt.toml#max_width' --registry loqui="$registry/loqui"
rustfmt.toml#max_width = 100
  as gens wrote it
  default  100, loqui packages/rust/rustfmt.toml:2
  path     rust.format.max_width, kept in sync
```

## The user edits a managed value

`trace` reports the edit with the value the next sync would write, and `sync` refuses to overwrite it:
the file holds a value gens did not write, a conflict, which `--keep` or `--replace` resolves.

```scrut
$ cp "$project/rustfmt.toml" rustfmt.keep
```

```scrut
$ perl -pi -e 's/^max_width = 100/max_width = 120/' "$project/rustfmt.toml"
```

```scrut
$ gens -C "$project" trace 'rustfmt.toml#max_width' --registry loqui="$registry/loqui"
rustfmt.toml#max_width = 120
  edited to 120 since gens wrote it; gens would write 100
  default  100, loqui packages/rust/rustfmt.toml:2
  path     rust.format.max_width, kept in sync
  to keep 120, run gens sync --keep; to write 100, run gens sync --replace
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
rustfmt.toml#max_width: conflict, edited to 120 since gens wrote it; gens would write 100, loqui default; --keep keeps it, --replace replaces it
[1]
```

`--keep` resolves it toward the file: the edit becomes an override in `gens.ncl`, at the path the
package defines the value at, and gens records the value as its own.

```scrut
$ cp "$project/gens.ncl" gens.keep && cp "$project/.gens/state.ncl" state.keep
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --keep
rustfmt.toml#max_width: kept in gens.ncl as rust.format.max_width
```

```scrut
$ tail -n 7 "$project/gens.ncl"
& {
  rust = {
    format = {
      max_width = 120,
    },
  },
}
```

```scrut
$ gens -C "$project" trace 'rustfmt.toml#max_width' --registry loqui="$registry/loqui"
rustfmt.toml#max_width = 120
  adopted by gens as the file held it
  set in   gens.ncl:7
  default  100, loqui packages/rust/rustfmt.toml:2
  path     rust.format.max_width, kept in sync
```

```scrut
$ mv gens.keep "$project/gens.ncl" && mv state.keep "$project/.gens/state.ncl"
```

```scrut
$ mv rustfmt.keep "$project/rustfmt.toml"
```

A value deleted since gens wrote it conflicts too; `--replace` resolves it toward the package and
writes the value again.

```scrut
$ cp "$project/rustfmt.toml" rustfmt.keep && perl -ni -e 'print unless /^max_width/' "$project/rustfmt.toml"
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
rustfmt.toml#max_width: conflict, deleted since gens wrote it; gens would write 100, loqui default; --replace writes it again
[1]
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --replace
rustfmt.toml#max_width: created 100, loqui default
```

```scrut
$ mv rustfmt.keep "$project/rustfmt.toml"
```

## The project customizes the package

A registry declares every value a default: a plain field replaces one, or adds one.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> & {
>   rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",
> }
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
Cargo.toml#lints.clippy.print_stdout: created "deny", set in gens.ncl:6
Cargo.toml#lints.clippy.todo: "deny" → "warn", set in gens.ncl:5
```

```scrut
$ grep -E '^(todo|print_stdout)' "$project/Cargo.toml"
todo = "warn"
print_stdout = "deny"
```

`trace` tells the project's values from the registry's, and names the line in `gens.ncl` that sets one.

```scrut
$ gens -C "$project" trace 'Cargo.toml#lints.clippy.todo' --registry loqui="$registry/loqui"
Cargo.toml#lints.clippy.todo = "warn"
  as gens wrote it
  set in   gens.ncl:5
  default  "deny", loqui packages/rust/lints.toml:14
  path     rust.lints.clippy.todo, kept in sync
```

```scrut
$ gens -C "$project" trace 'Cargo.toml#lints.clippy.unwrap_used' --registry loqui="$registry/loqui"
Cargo.toml#lints.clippy.unwrap_used = "warn"
  as gens wrote it
  default  "warn", loqui packages/rust/lints.toml:20
  path     rust.lints.clippy.unwrap_used, kept in sync
```

A table answers for every value gens wrote inside it, one line each.

```scrut
$ gens -C "$project" trace 'Cargo.toml#lints.clippy' --registry loqui="$registry/loqui" | head -n 3
Cargo.toml#lints.clippy: 13 values, as gens wrote them
  allow_attributes                 = "deny"  default, loqui packages/rust/lints.toml:12
  allow_attributes_without_reason  = "deny"  default, loqui packages/rust/lints.toml:13
```

Without its registry the project does not evaluate, and `trace` answers from the record of the
last sync, saying so.

```scrut
$ gens -C "$project" trace 'Cargo.toml#lints.clippy.todo' 2>&1 | grep -c 'does not evaluate'
1
```

A seeded value is the project's once written: a bump in the file stays.

```scrut
$ cp "$project/rust-toolchain.toml" toolchain.keep
```

```scrut
$ perl -pi -e 's/^channel = .*/channel = "1.100.2"/' "$project/rust-toolchain.toml"
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
```

```scrut
$ grep '^channel' "$project/rust-toolchain.toml"
channel = "1.100.2"
```

```scrut
$ mv toolchain.keep "$project/rust-toolchain.toml"
```

Set in `gens.ncl` instead, the value is kept in sync like every other override.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> & {
>   rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",
>   rust.toolchain.channel = "1.101.0",
> }
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
rust-toolchain.toml#toolchain.channel: "1.100.1" → "1.101.0", set in gens.ncl:7
```

```scrut
$ grep '^channel' "$project/rust-toolchain.toml"
channel = "1.101.0"
```

## Two packages write the same value

The sync is refused, naming both packages.

```scrut
$ mkdir extra && echo '{ width = { other = { width | default = 80, outputs = { "rustfmt.toml" = { max_width = other.width } } } } }' > extra/main.ncl
```

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> let extra = import extra in
> { registries = { loqui.git = "https://github.com/srnnkls/loqui", extra.path = "../extra" } }
> & loqui.rust
> & extra.width
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" 2>&1
error: rustfmt.toml#max_width: written by rust.format.max_width and by other.width as max_width
[1]
```

## Where registries come from

`registries` is read before anything is imported, so it holds literal data only.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let branch = "main" in
> let loqui = import loqui in
> { registries.loqui = { git = "https://github.com/srnnkls/loqui", branch = branch } }
> & loqui.rust
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" 2>&1
error: `registries.loqui.branch` holds literal data only
[1]
```

A directory given on the command line stands in for a registry `gens.ncl` declares, and only
for one.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --registry other="$registry/loqui" 2>&1
error: --registry other: gens.ncl declares no registry other
[1]
```

## The crate grows into a workspace

The table moves to `[workspace.lints]` and every crate inherits it.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> & {
>   rust.lints.clippy.todo = "warn",
>   rust.lints.clippy.print_stdout = "deny",
> }
> NCL
```

```scrut
$ cat >> "$project/Cargo.toml" <<'TOML'
> 
> [workspace]
> members = ["crates/*"]
> TOML
```

```scrut
$ mkdir -p "$project/crates/alpha/src" "$project/crates/beta/src"
```

```scrut
$ cat > "$project/crates/alpha/Cargo.toml" <<'TOML'
> [package]
> name = "alpha"
> version = "0.1.0"
> TOML
```

```scrut
$ cat > "$project/crates/beta/Cargo.toml" <<'TOML'
> [package]
> name = "beta"
> version = "0.1.0"
> TOML
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" | awk '{ sub(/[#:].*/, "", $1); print $1, (/ → / ? "replaced" : $2) }' | sort | uniq -c | sed 's/^ *//'
24 Cargo.toml created
20 Cargo.toml removed
2 Cargo.toml replaced
3 crates/alpha/Cargo.toml created
3 crates/beta/Cargo.toml created
```

```scrut
$ (cd "$project" && grep -c '^workspace = true' Cargo.toml crates/alpha/Cargo.toml crates/beta/Cargo.toml)
Cargo.toml:1
crates/alpha/Cargo.toml:3
crates/beta/Cargo.toml:3
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --check
```

## Per-package lints

With `layouts."Cargo.toml".lints = 'package`, each member holds the table and the root keeps no
`[workspace.lints]` table, not even an empty one.

```scrut
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> & {
>   layouts."Cargo.toml".lints = 'package,
> }
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c | sed 's/^ *//'
19 Cargo.toml created
21 Cargo.toml removed
19 crates/alpha/Cargo.toml created
1 crates/alpha/Cargo.toml removed
19 crates/beta/Cargo.toml created
1 crates/beta/Cargo.toml removed
```

```scrut
$ (cd "$project" && grep -E '^\[(workspace\.)?lints' Cargo.toml crates/alpha/Cargo.toml)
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
$ cat > "$project/gens.ncl" <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> NCL
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" > /dev/null
```

```scrut
$ perl -pi -e 's|^members = \["crates/\*"\]$|$&\nexclude = ["crates/beta"]|' "$project/Cargo.toml"
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
crates/beta/Cargo.toml#lints.workspace: removed true, loqui default
crates/beta/Cargo.toml#package.edition: removed { workspace = true }, loqui default
crates/beta/Cargo.toml#package.rust-version: removed { workspace = true }, loqui default
```

```scrut
$ cat "$project/crates/beta/Cargo.toml"
[package]
name = "beta"
version = "0.1.0"
```

## A member with lints of its own

Cargo refuses inherited lints beside a member's own, so the sync conflicts until the member's
lints move out; `--replace` does not write over a refusal.

```scrut
$ cp "$project/crates/alpha/Cargo.toml" alpha.keep
```

```scrut
$ cat >> "$project/crates/alpha/Cargo.toml" <<'TOML'
> 
> [lints.clippy]
> print_stdout = "deny"
> TOML
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
crates/alpha/Cargo.toml#lints.workspace: conflict, the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect]
[1]
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --replace
crates/alpha/Cargo.toml#lints.workspace: conflict, the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect]
[1]
```

```scrut
$ mv alpha.keep "$project/crates/alpha/Cargo.toml"
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --check
```

## A project using `.rustfmt.toml` keeps that name

```scrut
$ mkdir dotted && echo 'edition = "2024"' > dotted/.rustfmt.toml
```

```scrut
$ cat > dotted/Cargo.toml <<'TOML'
> [package]
> name = "dotted"
> version = "0.1.0"
> TOML
```

```scrut
$ cat > dotted/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> NCL
```

```scrut
$ gens -C dotted sync --registry loqui="$registry/loqui" > /dev/null
```

```scrut
$ ls -A dotted
.gens
.rustfmt.toml
Cargo.toml
deny.toml
gens.lock
gens.ncl
rust-toolchain.toml
```

```scrut
$ grep '^max_width' dotted/.rustfmt.toml
max_width = 100
```

## A package from no registry entry

A package the project writes itself has no registry entry to compare with; its lineage says so.

```scrut
$ mkdir loose && cat > loose/Cargo.toml <<'TOML'
> [package]
> name = "loose"
> version = "0.1.0"
> TOML
```

```scrut
$ cat > loose/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.git = "https://github.com/srnnkls/loqui" }
> & loqui.rust
> & { local = { outputs = { "rustfmt.toml" = { hard_tabs = false } } } }
> NCL
```

```scrut
$ gens -C loose sync --registry loqui="$registry/loqui" | grep hard_tabs
rustfmt.toml#hard_tabs: created false, from no registry entry
```

```scrut
$ gens -C loose trace 'rustfmt.toml#hard_tabs' --registry loqui="$registry/loqui"
rustfmt.toml#hard_tabs = false
  as gens wrote it
  default  none, no registry entry provides the package
  path     local.outputs."rustfmt.toml".hard_tabs, kept in sync
```

## A value the file already holds

A value the file holds where a package declares the same one is not gens's: gens did not write
it, so it neither updates nor removes it. `--adopt` takes over every such value and writes
nothing; `--keep` and `--replace` take them over too.

```scrut
$ mkdir agree && echo 'max_width = 100' > agree/rustfmt.toml
```

```scrut
$ echo '{ local = { outputs = { "rustfmt.toml" = { max_width = 100 } } } }' > agree/gens.ncl
```

```scrut
$ gens -C agree sync
```

```scrut
$ gens -C agree trace 'rustfmt.toml#max_width'
rustfmt.toml#max_width = 100
  holds what gens writes, but gens did not write it
  default  none, no registry entry provides the package
  path     local.outputs."rustfmt.toml".max_width, kept in sync
  to have gens keep it in sync, run gens sync --adopt
```

```scrut
$ gens -C agree sync --adopt
```

```scrut
$ gens -C agree trace 'rustfmt.toml#max_width' | sed -n 2p
  adopted by gens as the file held it
```

The value stays adopted until gens writes it: once the package declares another, the sync replaces
it, and from then on gens wrote it.

```scrut
$ echo '{ local = { outputs = { "rustfmt.toml" = { max_width = 110 } } } }' > agree/gens.ncl
```

```scrut
$ gens -C agree sync
rustfmt.toml#max_width: 100 → 110, from no registry entry
```

```scrut
$ gens -C agree trace 'rustfmt.toml#max_width' | sed -n 2p
  as gens wrote it
```

## Files written whole

A string writes its file whole, as text: gens owns all of it, a file in any format, and reports
and retracts it like a value. `import "…" as 'Text` reads one from the registry. A record still
writes values, into a file of their own too, and a file gens created goes once nothing gens
wrote is left in it. A file marked `gens.Seed` is a scaffold: it follows its seed until the
project edits it, and is the project's from then on.

The `common` registry holds a Pkl file and a package writing it, a TOML file and a seeded note.

```scrut
$ mkdir common whole && echo 'amends "package://example/hk@1#/Config.pkl"' > common/hk.pkl
```

```scrut
$ echo '{ common = import "common.ncl" }' > common/main.ncl
```

```scrut
$ cat > common/common.ncl <<'NCL'
> let gens = import gens in
> {
>   common = {
>     hook | default = import "hk.pkl" as 'Text,
>     tools | default = { hk = "1.2.0", pkl = "0.28.0" },
>   },
>   common.outputs = {
>     ".loqui/hk/common.pkl" = common.hook,
>     ".config/mise/conf.d/loqui.toml" = { tools = common.tools },
>     "NOTES.md" | gens.Seed = "Notes for this project.\n",
>   },
> }
> NCL
```

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let common = import common in
> { registries.common.path = "../common" }
> & common.common
> NCL
```

```scrut
$ gens -C whole sync
.config/mise/conf.d/loqui.toml#tools.hk: created "1.2.0", common default
.config/mise/conf.d/loqui.toml#tools.pkl: created "0.28.0", common default
.loqui/hk/common.pkl: created, common default
NOTES.md: created, common default
```

```scrut
$ cat whole/.loqui/hk/common.pkl whole/.config/mise/conf.d/loqui.toml
amends "package://example/hk@1#/Config.pkl"
[tools]
hk = "1.2.0"
pkl = "0.28.0"
```

```scrut
$ gens -C whole sync --check
```

```scrut
$ gens -C whole trace .loqui/hk/common.pkl
.loqui/hk/common.pkl, written whole
  as gens wrote it
  default  common hk.pkl:1
  path     common.hook, kept in sync
```

A seeded file follows its seed while it holds what gens wrote.

```scrut
$ perl -pi -e 's/this project/this repository/' common/common.ncl
```

```scrut
$ gens -C whole sync
NOTES.md: replaced, common default
```

```scrut
$ cat whole/NOTES.md
Notes for this repository.
```

`gens trace` reads it as gens wrote it, kept on its seed until the project edits it.

```scrut
$ gens -C whole trace NOTES.md
NOTES.md, written whole
  as gens wrote it
  default  common common.ncl:10
  path     common.outputs."NOTES.md", seeded, gens's until the project edits it
```

An edited file conflicts; an edited seeded file is the project's, whatever its seed holds.

```scrut
$ echo '// mine' >> whole/.loqui/hk/common.pkl
```

```scrut
$ echo 'More notes.' >> whole/NOTES.md
```

```scrut
$ perl -pi -e 's/this repository/this checkout/' common/common.ncl
```

```scrut
$ gens -C whole sync
.loqui/hk/common.pkl: conflict, edited since gens wrote it; gens would write the package's version, common default; --keep keeps it, --replace replaces it
[1]
```

```scrut
$ cp common/hk.pkl whole/.loqui/hk/common.pkl
```

```scrut
$ gens -C whole sync --check
```

```scrut
$ cat whole/NOTES.md
Notes for this repository.
More notes.
```

From the edit on, `gens trace` reads it as the project's.

```scrut
$ gens -C whole trace NOTES.md | sed -n 2p
  seeded by gens, the project's since
```

Dropping the package removes what it wrote and releases the seeded file.

```scrut
$ echo '{}' > whole/gens.ncl
```

```scrut
$ gens -C whole sync
.config/mise/conf.d/loqui.toml#tools.hk: removed "1.2.0", common default
.config/mise/conf.d/loqui.toml#tools.pkl: removed "0.28.0", common default
.loqui/hk/common.pkl: removed, common default
NOTES.md: released to the project, common default
```

```scrut
$ ls -A whole
.gens
NOTES.md
gens.lock
gens.ncl
```

A seed no output writes any more goes while it holds what gens wrote, as when a project's license
terms change.

```scrut
$ mkdir terms && cat > terms/gens.ncl <<'NCL'
> let gens = import gens in
> { license.outputs = { "LICENSE-MIT" | gens.Seed = "MIT\n", "LICENSE-APACHE" | gens.Seed = "Apache-2.0\n" } }
> NCL
```

```scrut
$ gens -C terms sync
LICENSE-APACHE: created, from no registry entry
LICENSE-MIT: created, from no registry entry
```

```scrut
$ echo 'Amended.' >> terms/LICENSE-APACHE
```

```scrut
$ cat > terms/gens.ncl <<'NCL'
> let gens = import gens in
> { license.outputs = { "LICENSE" | gens.Seed = "All rights reserved.\n" } }
> NCL
```

```scrut
$ gens -C terms sync
LICENSE: created, from no registry entry
LICENSE-APACHE: released to the project, from no registry entry
LICENSE-MIT: removed, from no registry entry
```

```scrut
$ ls terms
LICENSE
LICENSE-APACHE
gens.lock
gens.ncl
```

A file gens did not write conflicts until `--replace` writes the package's text over it.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let common = import common in
> { registries.common.path = "../common" }
> & common.common
> NCL
```

```scrut
$ mkdir -p whole/.loqui/hk && echo 'amends "old.pkl"' > whole/.loqui/hk/common.pkl
```

```scrut
$ gens -C whole sync | grep common.pkl
.loqui/hk/common.pkl: conflict, set outside gens; gens would write the package's version, common default; --keep keeps it, --replace replaces it
```

```scrut
$ gens -C whole sync --replace | grep common.pkl
.loqui/hk/common.pkl: replaced, common default
```

A template is a file in its own format with Nickel interpolations, `import "…" as 'Template`: a
function of the values its interpolations name, which returns the text. A value the caller leaves
out breaks the template's contract.

```scrut
$ cat > common/python.pkl <<'PKL'
> amends "package://example/hk@1#/Config.pkl"
> python = "%{python}"
> PKL
```

```scrut
$ cat > common/templated.ncl <<'NCL'
> { templated = { python | default = "3.13", outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as 'Template) { python = templated.python } } } }
> NCL
```

```scrut
$ echo '{ templated = import "templated.ncl" }' > common/main.ncl
```

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let common = import common in
> { registries.common.path = "../common" }
> & common.templated
> NCL
```

```scrut
$ gens -C whole sync | grep python
.loqui/hk/python.pkl: created, common default
```

```scrut
$ cat whole/.loqui/hk/python.pkl
amends "package://example/hk@1#/Config.pkl"
python = "3.13"
```

The text is computed from one package value, which `trace` names as its path: setting
`templated.python` in `gens.ncl` changes the file, though `--keep` cannot write an edit back
through the template.

```scrut
$ gens -C whole trace .loqui/hk/python.pkl | grep path
  path     computed from templated.python, kept in sync
```

```scrut
$ cat > common/templated.ncl <<'NCL'
> { templated = { values | default = {}, outputs = { ".loqui/hk/python.pkl" = (import "python.pkl" as 'Template) templated.values } } }
> NCL
```

```scrut
$ gens -C whole sync 2>&1 | head -n 2
error: contract broken by the caller
       missing field `python`
```

A record marked `gens.Seed` seeds every value in it.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let gens = import gens in
> { seeded = { outputs = { "seed.toml" | gens.Seed = { a = 1 } } } }
> NCL
```

```scrut
$ gens -C whole sync | grep seed
seed.toml#a: created 1, from no registry entry
```

`gens trace` says so: the value is the project's from then on.

```scrut
$ gens -C whole trace 'seed.toml#a'
seed.toml#a = 1
  seeded by gens, the project's since
  default  none, no registry entry provides the package
  path     seeded.outputs."seed.toml".a, seeded once
```

```scrut
$ echo 'a = 2' > whole/seed.toml
```

```scrut
$ gens -C whole sync --check
```

A file with a layout takes values, a record of values needs a format gens edits, and a file written
whole has one writer.

```scrut
$ echo '{ text = { outputs = { "rustfmt.toml" = "max_width = 80" } } }' > whole/gens.ncl
```

```scrut
$ gens -C whole sync 2>&1
error: text: rustfmt.toml has a layout, which places values into it; its output is a record
[1]
```

```scrut
$ echo '{ text = { outputs = { "notes.txt" = { line = "x" } } } }' > whole/gens.ncl
```

```scrut
$ gens -C whole sync 2>&1
error: notes.txt: gens writes values into TOML, JSON and YAML; any other file is written whole, as text
[1]
```

```scrut
$ echo '{ one = { outputs = { "notes.txt" = "a" } }, two = { outputs = { "notes.txt" = "b" } } }' > whole/gens.ncl
```

```scrut
$ gens -C whole sync 2>&1
error: notes.txt: written by two.outputs."notes.txt" and by one.outputs."notes.txt"; a file written whole has one writer
[1]
```

A file written whole that an output turns into values is released, and `--replace` takes over the
values it already holds.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let gens = import gens in
> { ci = { outputs = { "ci.yml" | gens.Seed = "name: ci\non: push\n" } } }
> NCL
```

```scrut
$ gens -C whole sync | grep ci.yml
ci.yml: created, from no registry entry
```

```scrut
$ echo '{ ci = { outputs = { "ci.yml" = { name = "ci", permissions.contents = "read" } } } }' > whole/gens.ncl
```

```scrut
$ gens -C whole sync --replace
ci.yml#permissions.contents: created "read", from no registry entry
ci.yml: released to the project, from no registry entry
```

```scrut
$ cat whole/ci.yml
name: ci
on: push
permissions:
  contents: read
```

A data file holds plain data; an enum tag or variant fails where it is declared.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> { ci = { outputs = { "ci.toml" = { license.terms = 'Mit { holder = "Ines Bakker" } } } } }
> NCL
```

```scrut
$ gens -C whole sync 2>&1
error: ci.toml#license.terms: 'Mit has no form in a data file; match it to plain data
[1]
```

```scrut
$ cat > whole/gens.ncl <<'NCL'
> { ci = { outputs = { "ci.toml" = { licenses = ['Mit, 'Apache2] } } } }
> NCL
```

```scrut
$ gens -C whole sync 2>&1
error: ci.toml#licenses: 'Mit has no form in a data file; match it to plain data
[1]
```

A file written whole marked `gens.Executable` on its key in `outputs` carries the execute bits.
gens sets them again while the file is its own.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let gens = import gens in
> { tools = { check | default = "#!/bin/sh\necho ok\n", outputs = { "bin/check" | gens.Executable = tools.check } } }
> NCL
```

```scrut
$ gens -C whole sync | grep bin
bin/check: created, from no registry entry
```

```scrut
$ whole/bin/check
ok
```

```scrut
$ chmod -x whole/bin/check
```

```scrut
$ gens -C whole trace bin/check | head -n 2
bin/check, written whole
  as gens wrote it, but not executable; gens sets its execute bits
```

```scrut
$ gens -C whole sync --check
bin/check: made executable, from no registry entry
[1]
```

```scrut
$ gens -C whole sync
bin/check: made executable, from no registry entry
```

```scrut
$ whole/bin/check
ok
```

The mark is for a file written whole; a record's values share their file with the project.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let gens = import gens in
> { tools = { outputs = { "tools.toml" | gens.Executable = { a = 1 } } } }
> NCL
```

```scrut
$ gens -C whole sync 2>&1
error: tools: tools.toml is marked gens.Executable, which marks only a file written whole as text
[1]
```

## A registry's packages declare defaults

Every value a registry's package declares is a default, so a project overrides it with a plain
field. A package value at any other priority is refused, naming it.

```scrut
$ mkdir strict own && echo '{ strict = import "strict.ncl" }' > strict/main.ncl
```

```scrut
$ cat > strict/strict.ncl <<'NCL'
> { strict = { data.name = "x", data.size = 1, outputs = { "strict.toml" = { name = strict.data.name } } } }
> NCL
```

```scrut
$ cat > own/gens.ncl <<'NCL'
> let strict = import strict in
> { registries.strict.path = "../strict" }
> & strict.strict
> NCL
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.data.name and 1 more value are not `| default`; a package declares every value a default, data through `gens.defaults`, so a project overrides one with a plain field
[1]
```

`outputs` only routes a package's values: a constant it writes itself has no field a project
overrides, and is refused too. A value computed from the package's values passes, and so does one
declared `| default` or `gens.Seed`.

```scrut
$ cat > strict/strict.ncl <<'NCL'
> let gens = import gens in
> { strict = gens.defaults { data.name = "x" } & { outputs = { "strict.toml" = { name = "v%{strict.data.name}", tier | default = "free", size = 1 } } } }
> NCL
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.outputs."strict.toml".size is a constant; declare it as a package field `| default` and route it
[1]
```

`gens.defaults` makes every value in a record a default; a plain field in `gens.ncl` overrides one.

```scrut
$ cat > strict/strict.ncl <<'NCL'
> let gens = import gens in
> { strict = gens.defaults { data = { name = "x", size = 1 } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
> NCL
```

```scrut
$ gens -C own sync
strict.toml#name: created "x", strict default
```

```scrut
$ cat > own/gens.ncl <<'NCL'
> let strict = import strict in
> { registries.strict.path = "../strict" }
> & strict.strict
> & { strict.data.name = "y" }
> NCL
```

```scrut
$ gens -C own sync
strict.toml#name: "x" → "y", set in gens.ncl:4
```

```scrut
$ cat own/strict.toml
name = "y"
```

`gens.defaults` rebuilds a record's fields, which drops their annotations: a marked field inside
it is refused, and goes beside it instead.

```scrut
$ cat > strict/strict.ncl <<'NCL'
> let gens = import gens in
> { strict = gens.defaults { data = { name | gens.Seed = "x" } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
> NCL
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.ncl: `gens.defaults` would drop the annotations on data.name; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ cat > strict/strict.ncl <<'NCL'
> let gens = import gens in
> { strict = { data.name | gens.Seed | default = "x" } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
> NCL
```

```scrut
$ gens -C own sync --check
```

## A git registry

A git registry is fetched into a store every project shares, one read-only directory per
commit under the user's cache, and pinned to its commit in `gens.lock`. The project keeps only
the lock and `.gens/state.ncl`. gens's core library is a git registry too, `dir = "core"` in the
gens repository, pinned like any other at the running gens's tag when the lock pins it at none.
`GENS_CORE_GIT` names a clone to fetch it from; the lock names the gens repository.

The loqui registry, committed to a git repository:

```scrut
$ cp -R "$registry/loqui" loqui-git
```

```scrut
$ git -C loqui-git init -q -b main
```

```scrut
$ git -C loqui-git add gens.ncl packages
```

```scrut
$ git -C loqui-git commit -qm loqui
```

```scrut
$ mkdir fetched && cat > fetched/Cargo.toml <<'TOML'
> [package]
> name = "fetched"
> version = "0.1.0"
> TOML
```

```scrut
$ cat > fetched/gens.ncl <<NCL
> let loqui = import loqui in
> { registries.loqui.git = "$PWD/loqui-git" }
> & loqui.rust
> NCL
```

```scrut
$ gens -C fetched sync | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c | sed 's/^ *//'
23 Cargo.toml created
10 deny.toml created
3 rust-toolchain.toml created
4 rustfmt.toml created
```

```scrut
$ ls -A fetched/.gens
state.ncl
```

The store holds one directory per commit: loqui's head and the core library's tagged commit.

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources"
[0-9a-f]{40} (regex)
[0-9a-f]{40} (regex)
```

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources/$(git -C loqui-git rev-parse HEAD)"
gens.ncl
packages
```

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources/$(git -C "$GENS_CORE_GIT" rev-parse HEAD)"
core
```

```scrut
$ cat fetched/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    gens = {
      git = "https://github.com/srnnkls/gens",
      tag = "v*", (glob)
      dir = "core",
      commit = "[0-9a-f]{40}", (regex)
    },
    loqui = {
      git = "*/loqui-git", (glob)
      commit = "[0-9a-f]{40}", (regex)
    },
  },
}
```

The pins are those same commits.

```scrut
$ grep -e "$(git -C "$GENS_CORE_GIT" rev-parse HEAD)" -e "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
      commit = "[0-9a-f]{40}", (regex)
      commit = "[0-9a-f]{40}", (regex)
```

A sync keeps the pin when the registry moves on; `update` moves it, and the next sync writes
what changed.

```scrut
$ perl -pi -e 's/lto = "thin"/lto = "fat"/' loqui-git/packages/rust/main.ncl
```

```scrut
$ git -C loqui-git add packages
```

```scrut
$ git -C loqui-git commit -qm "fat lto"
```

```scrut
$ gens -C fetched sync
```

```scrut
$ gens -C fetched update
gens: [0-9a-f]{7} is current (regex)
loqui: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

```scrut
$ gens -C fetched sync
Cargo.toml#profile.release.lto: "thin" → "fat", loqui default
```

The core library stays pinned to its tagged commit; loqui moves to its new head.

```scrut
$ grep -e "$(git -C "$GENS_CORE_GIT" rev-parse HEAD)" -e "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
      commit = "[0-9a-f]{40}", (regex)
      commit = "[0-9a-f]{40}", (regex)
```

`trace` names the commit a value's default comes from, loqui's head.

```scrut
$ gens -C fetched trace 'Cargo.toml#profile.release.lto'
Cargo.toml#profile.release.lto = "fat"
  as gens wrote it
  default  "fat", loqui [0-9a-f]{7} packages/rust/main\.ncl:11 (regex)
  path     rust.release.lto, kept in sync
```

```scrut
$ gens -C fetched trace 'Cargo.toml#profile.release.lto' | grep -c "loqui $(git -C loqui-git rev-parse --short=7 HEAD) "
1
```

A check needs every git registry pinned.

```scrut
$ mv fetched/gens.lock gens.lock.keep
```

```scrut
$ gens -C fetched sync --check 2>&1
error: registry gens is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ mv gens.lock.keep fetched/gens.lock
```

## gens's core library across releases

The core's manifest names the gens releases that read it, and a sync keeps the core's pin while
the running gens is one of them: the lock does not follow the gens installed. Here the lock pins
the core at the next patch release, the same core.

```scrut
$ perl -pi -e "s/tag = \"v$version\"/tag = \"v$version_next\"/" fetched/gens.lock && cp fetched/gens.lock later.lock
```

```scrut
$ gens -C fetched sync && cmp fetched/gens.lock later.lock
```

```scrut
$ gens -C fetched sync --check
```

The language server resolves offline from that pin.

```scrut
$ gens resolve "$PWD/fetched/gens.ncl" | jq -r '.packages.top_level.gens | startswith(env.XDG_CACHE_HOME)'
true
```

A clone named by `GENS_CORE_GIT` only serves the fetch: another one moves no pin.

```scrut
$ git clone -q --mirror "$GENS_CORE_GIT" gens-mirror
```

```scrut
$ GENS_CORE_GIT="$PWD/gens-mirror" gens -C fetched sync && cmp fetched/gens.lock later.lock
```

`gens update` without names refreshes every pin but leaves the core at its tag, even a tag newer
than the running gens: only `gens update gens` moves it.

```scrut
$ gens -C fetched update > /dev/null && cmp fetched/gens.lock later.lock
```

A core needing a newer gens is refused, and the lock stays as it was. `gens update gens` pins the
core of the running gens instead.

```scrut
$ perl -0pi -e "s/tag = \"v$version_next\",\n(\s*)dir = \"core\",\n(\s*)commit = \"[0-9a-f]+\"/tag = \"v99.0.0\",\n\1dir = \"core\",\n\2commit = \"$(git -C "$GENS_CORE_GIT" rev-parse v99.0.0)\"/" fetched/gens.lock && cp fetched/gens.lock future.lock
```

```scrut
$ gens -C fetched sync 2>&1
error: registry gens (gens.lock: v99.0.0) needs gens 99.0 or newer, and this is gens *; install a newer gens (glob)
[1]
```

```scrut
$ cmp fetched/gens.lock future.lock
```

```scrut
$ gens -C fetched update gens
gens: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

```scrut
$ grep -c -e "tag = \"v$version\"" -e "$(git -C "$GENS_CORE_GIT" rev-parse "v$version")" fetched/gens.lock
2
```

A newer gens reads an older core, here one from before cores named the gens they need and
imported what gens writes as virtual files, and keeps its pin.

```scrut
$ perl -0pi -e "s/tag = \"v$version\",\n(\s*)dir = \"core\",\n(\s*)commit = \"[0-9a-f]+\"/tag = \"v0.2.0\",\n\1dir = \"core\",\n\2commit = \"$(git -C "$GENS_CORE_GIT" rev-parse v0.2.0)\"/" fetched/gens.lock && cp fetched/gens.lock old.lock
```

```scrut
$ gens -C fetched sync && cmp fetched/gens.lock old.lock
```

```scrut
$ gens -C fetched sync --check
```

```scrut
$ gens -C fetched update gens > /dev/null && gens -C fetched sync
```

A `gens` registry from another repository is a fork, whose tags are its own releases: only its
manifest names the gens it needs.

```scrut
$ mkdir -p fork && echo "{ registries.gens = { git = \"$GENS_CORE_GIT\", tag = \"v1.0.0\", dir = \"core\" } }" > fork/gens.ncl
```

```scrut
$ gens -C fork sync && grep -c 'tag = "v1.0.0"' fork/gens.lock
1
```

## A registry's own registries

A registry's manifest, its `gens.ncl`, declares the registries it imports under names of its
own, in every file of the registry, and the gens it works with: the oldest, as `"0.1"`, or a range. A `path` there is relative
to the registry.

```scrut
$ mkdir -p extra/base nested && echo '{ registries.base.path = "base", gens = "0.1" }' > extra/gens.ncl
```

```scrut
$ echo '{ tool = import "tool.ncl" }' > extra/main.ncl
```

```scrut
$ cat > extra/tool.ncl <<'NCL'
> let base = import base in
> { tool = { outputs = { "rustfmt.toml" = base.format } } }
> NCL
```

```scrut
$ echo '{ format = { max_width = 90 } }' > extra/base/main.ncl
```

```scrut
$ cat > nested/gens.ncl <<'NCL'
> let extra = import extra in
> { registries.extra.path = "../extra" }
> & extra.tool
> NCL
```

```scrut
$ gens -C nested sync
rustfmt.toml#max_width: created 90, extra default
```

```scrut
$ cat nested/rustfmt.toml
max_width = 90
```

A core without `place` and `layouts` leaves each output's files as the output writes them.

```scrut
$ mkdir -p bare-core bare && echo '{}' > bare-core/main.ncl
```

```scrut
$ cat > bare/gens.ncl <<'NCL'
> let extra = import extra in
> { registries = { extra.path = "../extra", gens.path = "../bare-core" } }
> & extra.tool
> NCL
```

```scrut
$ gens -C bare sync
rustfmt.toml#max_width: created 90, extra default
```

A core from before layouts, placing files by `kinds`, is refused rather than read without its
placement.

```scrut
$ echo '{ place = fun kinds facts files => files, kinds = {} }' > bare-core/main.ncl
```

```scrut
$ gens -C bare sync 2>&1
error: gens's core library defines `place` without `layouts`, as cores before v0.1.5 do, which this gens does not read
[1]
```

A registry needing another gens is refused, and so is one declaring gens's core library, `gens`, itself.

```scrut
$ echo '{ gens = "99.0" }' > extra/gens.ncl
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra needs gens 99.0 or newer; this is gens * (glob)
[1]
```

```scrut
$ echo '{ gens = ">=0.1, <0.2" }' > extra/gens.ncl
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra needs gens >=0.1, <0.2; this is gens * (glob)
[1]
```

```scrut
$ echo '{ registries.gens.path = "base" }' > extra/gens.ncl
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra: `gens` is gens's core library, which every registry imports; a manifest names the gens it needs as `gens = "0.1"`
[1]
```

## Outputs beyond a literal record

gens reads which value an output writes from the record literal defining `outputs`. A file another
expression adds, an `if` beside the literal or a second definition of `outputs`, is written whole
from the package's `outputs`, and the literal's values keep their references.

```scrut
$ mkdir beyond
```

```scrut
$ cat > beyond/gens.ncl <<'NCL'
> let dist = true in
> {
>   tool = {
>     width | default = 90,
>     outputs =
>       { "rustfmt.toml" = { max_width = tool.width } }
>       & (if dist then { "dist.toml" = { ci = "github" } } else {}),
>   }
>   & (if dist then { outputs."extra.toml" = { on = true } } else {}),
> }
> NCL
```

```scrut
$ gens -C beyond sync
dist.toml#ci: created "github", from no registry entry
extra.toml#on: created true, from no registry entry
rustfmt.toml#max_width: created 90, from no registry entry
```

## A null value

A `null` is written where the file's format has one: a YAML trigger without settings, as
GitHub's `pull_request:`.

```scrut
$ mkdir nulls
```

```scrut
$ cat > nulls/gens.ncl <<'NCL'
> {
>   ci.outputs.".github/workflows/ci.yml" = {
>     on = { pull_request = null, push.branches = ["main"] },
>   },
> }
> NCL
```

```scrut
$ gens -C nulls sync
.github/workflows/ci.yml#on.pull_request: created null, from no registry entry
.github/workflows/ci.yml#on.push.branches[="main"]: created "main", from no registry entry
```

```scrut
$ cat nulls/.github/workflows/ci.yml
"on":
  pull_request: null
  push:
    branches:
      - main
```

## Comments from data files

A comment written beside a value in a YAML or TOML data file goes with the value into the file
gens writes: the comment ending the value's line, and the comment lines above it.

```scrut
$ mkdir commented
```

```scrut
$ cat > commented/steps.yml <<'YAML'
> # the workflow's name
> name: ci # shown in the checks
> steps:
>   # check out without credentials
>   - uses: actions/checkout@aaa # v4.3.0
>     with:
>       persist-credentials: false
>   - run: "mise run check" # the gate
> YAML
```

```scrut
$ cat > commented/gens.ncl <<'NCL'
> let gens = import gens in
> let data = import "steps.yml" in
> {
>   ci.outputs.".github/workflows/ci.yml" = {
>     name = data.name,
>     jobs.gate.steps = gens.freeze data.steps,
>   },
> }
> NCL
```

```scrut
$ gens -C commented sync
.github/workflows/ci.yml#jobs.gate.steps: created [{"uses": "actions/checkout@aaa", "with…, from no registry entry
.github/workflows/ci.yml#name: created "ci", from no registry entry
```

```scrut
$ cat commented/.github/workflows/ci.yml
# the workflow's name
name: ci # shown in the checks
jobs:
  gate:
    steps:
      # check out without credentials
      - uses: actions/checkout@aaa # v4.3.0
        with:
          persist-credentials: false
      - run: "mise run check" # the gate
```

A second sync finds every comment in place.

```scrut
$ gens -C commented sync --check
```

A value the project overrides carries no comment from the data file, and gens takes out the
one it wrote.

```scrut
$ sed -i.bak 's|name = data.name|name = "release"|' commented/gens.ncl
```

```scrut
$ gens -C commented sync
.github/workflows/ci.yml#name: "ci" → "release", from no registry entry
```

```scrut
$ head -2 commented/.github/workflows/ci.yml
name: release
jobs:
```

A TOML data file's comments come along the same way.

```scrut
$ cat > commented/rust-lints.toml <<'TOML'
> [rust]
> # never in this crate
> unsafe_code = "forbid" # see SECURITY.md
> TOML
```

```scrut
$ cat >> commented/gens.ncl <<'NCL'
> & { lints.outputs."lints.toml" = (import "rust-lints.toml") }
> NCL
```

```scrut
$ gens -C commented sync
lints.toml#rust.unsafe_code: created "forbid", from no registry entry
```

```scrut
$ cat commented/lints.toml
[rust]
# never in this crate
unsafe_code = "forbid" # see SECURITY.md
```

A `.json` file is strict JSON and takes no comments; a `.jsonc` file takes them as `//` lines.

```scrut
$ cat >> commented/gens.ncl <<'NCL'
> & {
>   json.outputs."strict.json" = { name = data.name },
>   jsonc.outputs."loose.jsonc" = { name = data.name },
> }
> NCL
```

```scrut
$ gens -C commented sync
loose.jsonc#name: created "ci", from no registry entry
strict.json#name: created "ci", from no registry entry
```

```scrut
$ cat commented/strict.json commented/loose.jsonc
{
  "name": "ci"
}
{
  // the workflow's name
  "name": "ci" // shown in the checks
}
```

Adopting a file gens did not write takes over the comment ending a value's line where the data
file ends that line with one, so a pin's version comment follows the new pin.

```scrut
$ mkdir -p pinned/.github/workflows
```

```scrut
$ cat > pinned/steps.yml <<'YAML'
> steps:
>   - uses: jdx/mise-action@222 # v5.4.0
>   - uses: actions/checkout@aaa # v4
> YAML
```

```scrut
$ cat > pinned/gens.ncl <<'NCL'
> let gens = import gens in
> let data = import "steps.yml" in
> { ci.outputs.".github/workflows/ci.yml".jobs.gate.steps = gens.freeze data.steps }
> NCL
```

```scrut
$ cat > pinned/.github/workflows/ci.yml <<'YAML'
> jobs:
>   gate:
>     # the gate
>     steps:
>       - uses: jdx/mise-action@111 # v5.3.0
>       - uses: actions/checkout@aaa # v4
> YAML
```

```scrut
$ gens -C pinned sync --replace
.github/workflows/ci.yml#jobs.gate.steps: [{"uses": "jdx/mise-action@111"}, {"use… → [{"uses": "jdx/mise-action@222"}, {"use…, from no registry entry
```

```scrut
$ cat pinned/.github/workflows/ci.yml
jobs:
  gate:
    # the gate
    steps:
      - uses: jdx/mise-action@222 # v5.4.0
      - uses: actions/checkout@aaa # v4
```

Adopting takes over a scalar standing where a table is declared, and the table replaces it.

```scrut
$ mkdir reshaped && printf '[tools]\nrust = "1.100.1"\n' > reshaped/mise.toml
```

```scrut
$ cat > reshaped/gens.ncl <<'NCL'
> {
>   tools.outputs."mise.toml".tools.rust = {
>     version = "1.100.1",
>     components = ["clippy", "rustfmt"],
>   },
> }
> NCL
```

```scrut
$ gens -C reshaped sync | grep -c conflict
3
```

```scrut
$ gens -C reshaped sync --replace > /dev/null && cat reshaped/mise.toml
[tools]
rust = { components = ["clippy", "rustfmt"], version = "1.100.1" }
```
