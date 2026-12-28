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

`--replace` leaves what the project added to a list, which conflicts with nothing.

```scrut
$ mkdir added && echo '{ own.outputs."lint.toml" = { select = ["E", "F"], line = 100 } }' > added/gens.ncl
```

```scrut
$ gens -C added sync > /dev/null && printf 'select = ["E", "F", "SIM"]\nline = 88\n' > added/lint.toml
```

```scrut
$ gens -C added sync --replace
lint.toml#line: 88 → 100, from no registry entry
```

```scrut
$ cat added/lint.toml
select = ["E", "F", "SIM"]
line = 100
```

```scrut
$ sed -i.bak 's/"E", "F"/"E"/' added/gens.ncl && gens -C added sync --replace
lint.toml#select[="F"]: removed "F", from no registry entry
```

```scrut
$ cat added/lint.toml
select = ["E", "SIM"]
line = 100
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

## Two entries bring the same package

A package two entries share is merged once, and its values trace to the line it declares them on.

```scrut
$ mkdir -p twice/tools/fmt twice/tools/lint && cat > twice/tools/gens.ncl <<'NCL'
> { name = "tools", packages = { fmt = "fmt", lint = "lint" } }
> NCL
```

```scrut
$ cat > twice/tools/hk.ncl <<'NCL'
> {
>   hk = {
>     name | default = "hk",
>     jobs | default = 4,
>     stash | default = false,
>     skip | default = ["merge", "rebase"],
>     outputs."hk.json" = { name = hk.name, jobs = hk.jobs, stash = hk.stash, skip = hk.skip },
>     outputs."hk.txt" = "%{hk.name}\n",
>   },
> }
> NCL
```

```scrut
$ echo 'import "../hk.ncl"' | tee twice/tools/fmt/main.ncl > twice/tools/lint/main.ncl
```

```scrut
$ cat > twice/gens.ncl <<'NCL'
> let tools = import tools in
> { registries.tools.path = "tools" } & tools.fmt & tools.lint
> NCL
```

```scrut
$ gens -C twice sync
hk.json#jobs: created 4, tools default
hk.json#name: created "hk", tools default
hk.json#skip[="merge"]: created "merge", tools default
hk.json#skip[="rebase"]: created "rebase", tools default
hk.json#stash: created false, tools default
hk.txt: created, tools default
```

```scrut
$ gens -C twice trace hk.json | grep default
  jobs   = 4       default, tools hk.ncl:4
  name   = "hk"    default, tools hk.ncl:3
  skip   "merge"   default, tools hk.ncl:6
  skip   "rebase"  default, tools hk.ncl:6
  stash  = false   default, tools hk.ncl:5
```

```scrut
$ gens -C twice trace hk.txt | grep default
  default  tools hk.ncl:8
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

The same holds in a `.jsonc` file, whose comments and trailing commas are no error.

```scrut
$ mkdir editor && cat > editor/gens.ncl <<'NCL'
> let gens = import gens in
> {
>   editor.outputs."settings.jsonc".rulers.default =
>     gens.alone "the editor takes either its default rulers or yours" true,
> }
> NCL
```

```scrut
$ cat > editor/settings.jsonc <<'JSONC'
> {
>   // where lines end
>   "rulers": {
>     "column": 100, // the team's width
>   },
> }
> JSONC
```

```scrut
$ gens -C editor sync
settings.jsonc#rulers.default: conflict, the editor takes either its default rulers or yours
[1]
```

```scrut
$ sed -i.orig '/column/d' editor/settings.jsonc && gens -C editor sync
settings.jsonc#rulers.default: created true, from no registry entry
```

```scrut
$ cat editor/settings.jsonc
{
  // where lines end
  "rulers": {
    "default": true
  },
}
```

What gens wrote beside such a value is no reason to refuse it, a table written as one value
included:

```scrut
$ mkdir alone && cat > alone/gens.ncl <<'NCL'
> let gens = import gens in
> {
>   own.outputs."a.toml".lints = {
>     workspace = gens.alone "it stands alone" true,
>     clippy = gens.freeze { all = "deny" },
>   },
> }
> NCL
```

```scrut
$ gens -C alone sync && gens -C alone sync --check
a.toml#lints.clippy: created { all = "deny" }, from no registry entry
a.toml#lints.workspace: created true, from no registry entry
```

```scrut
$ perl -pi -e 's/^\[lints\]\n/[lints]\nmine = 1\n/' alone/a.toml && gens -C alone sync --check
a.toml#lints.workspace: conflict, it stands alone
[1]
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

## Keys that need quotes

An address quotes a key that is not bare, and a value under one keeps its lineage whatever the key
holds: a bracket, a quote or a backslash.

```scrut
$ mkdir quoted && cat > quoted/gens.ncl <<'NCL'
> {
>   ruff.outputs."ruff.toml".lint.per-file-ignores = {
>     "tests/[ab]*.py" = ["S101"],
>     "say \"hi\".py" = ["S102"],
>     "back\\slash.py" = ["S103"],
>   },
> }
> NCL
```

```scrut
$ gens -C quoted sync
ruff.toml#lint.per-file-ignores."tests/[ab]*.py"[="S101"]: created "S101", from no registry entry
ruff.toml#lint.per-file-ignores.'back\slash.py'[="S103"]: created "S103", from no registry entry
ruff.toml#lint.per-file-ignores.'say "hi".py'[="S102"]: created "S102", from no registry entry
```

```scrut
$ gens -C quoted trace 'ruff.toml#lint.per-file-ignores."tests/[ab]*.py"'
ruff.toml#lint.per-file-ignores."tests/[ab]*.py": 1 value, as gens wrote it
  "S101"  from no registry entry
```

The columns of a trace line up whatever letters a key or a value holds:

```scrut
$ mkdir lettered && echo '{ own.outputs."a.toml".t = { "höhe" = "weiß", material = "schwarz" } }' > lettered/gens.ncl && gens -C lettered sync > /dev/null && gens -C lettered trace 'a.toml#t'
a.toml#t: 2 values, as gens wrote them
  "höhe"    = "weiß"     from no registry entry
  material  = "schwarz"  from no registry entry
```

Text that is no address fails, saying how one is written:

```scrut
$ gens -C quoted trace 'ruff.toml#lint..select' 2>&1 | head -n 1
error: invalid value 'ruff.toml#lint..select' for '<ADDRESS>': lint..select: a value's address is written `a.b`, a list element's `a.b[="x"]`, a table's in a keyed list `a.b[name="x"]`, a value's in that table `a.b[name="x"].c`
```

## Lists of tables

A list of tables has no order gens could edit by, so a package declares one as a record marked
`gens.Keyed` with the field that tells its tables apart. gens writes the record as the list, each
table with that field set to its key, and owns each field of a table on its own.

```scrut
$ mkdir -p keyed/deny listed && echo '{ name = "keyed", packages = { deny = "deny" } }' > keyed/gens.ncl
```

```scrut
$ cat > keyed/deny/deny.toml <<'TOML'
> [bans.deny.openssl]
> wrappers = ["native-tls"]
> reason = "use rustls"
> TOML
```

```scrut
$ cat > keyed/deny/main.ncl <<'NCL'
> let gens = import gens in
> {
>   cargo-deny =
>     gens.defaults (import "deny.toml")
>     & {
>       bans.deny | gens.Keyed "crate" | optional,
>       outputs = { "deny.toml" = { bans = cargo-deny.bans } },
>     },
> }
> NCL
```

A project adds a table or overrides a value in one with plain fields; a table written by hand
stays the project's.

```scrut
$ cat > listed/gens.ncl <<'NCL'
> let keyed = import keyed in
> { registries.keyed.path = "../keyed" }
> & keyed.deny
> & { cargo-deny.bans.deny.redb.wrappers = ["store"] }
> NCL
```

```scrut
$ cat > listed/deny.toml <<'TOML'
> [[bans.deny]]
> crate = "regex" # by hand
> TOML
```

```scrut
$ gens -C listed sync
deny.toml#bans.deny[crate="openssl"]: created { crate = "openssl" }, keyed default
deny.toml#bans.deny[crate="openssl"].reason: created "use rustls", keyed default
deny.toml#bans.deny[crate="openssl"].wrappers: created ["native-tls"], keyed default
deny.toml#bans.deny[crate="redb"]: created { crate = "redb" }, set in gens.ncl:4
deny.toml#bans.deny[crate="redb"].wrappers: created ["store"], set in gens.ncl:4
```

```scrut
$ cat listed/deny.toml
[[bans.deny]]
crate = "regex" # by hand

[[bans.deny]]
crate = "openssl"
reason = "use rustls"
wrappers = ["native-tls"]

[[bans.deny]]
crate = "redb"
wrappers = ["store"]
```

```scrut
$ gens -C listed sync --check
```

```scrut
$ gens -C listed trace 'deny.toml#bans.deny'
deny.toml#bans.deny: 5 values, as gens wrote them
  [crate="openssl"]           = { crate = "openssl" }  default, keyed deny/deny.toml:2
  [crate="openssl"].reason    = "use rustls"           default, keyed deny/deny.toml:3
  [crate="openssl"].wrappers  = ["native-tls"]         default, keyed deny/deny.toml:2
  [crate="redb"]              = { crate = "redb" }     set in gens.ncl:4
  [crate="redb"].wrappers     = ["store"]              set in gens.ncl:4
```

```scrut
$ gens -C listed trace 'deny.toml#bans.deny[crate="redb"]'
deny.toml#bans.deny[crate="redb"]: 2 values, as gens wrote them
  [crate="redb"]           = { crate = "redb" }  set in gens.ncl:4
  [crate="redb"].wrappers  = ["store"]           set in gens.ncl:4
```

`--keep` writes an edited field into `gens.ncl` as an override, but not a deleted one, since an
override adds values and takes none away.

```scrut
$ sed -i.bak 's/use rustls/rustls only/' listed/deny.toml && gens -C listed sync --keep
deny.toml#bans.deny[crate="openssl"].reason: kept in gens.ncl as cargo-deny.bans.deny.openssl.reason
```

```scrut
$ grep -A3 'openssl' listed/gens.ncl
        openssl = {
          reason = "rustls only",
        },
      },
```

```scrut
$ sed -i.bak '/^& {$/,$d' listed/gens.ncl && gens -C listed sync
deny.toml#bans.deny[crate="openssl"].reason: "rustls only" → "use rustls", keyed default
```

```scrut
$ gens -C listed trace 'deny.toml#bans.deny[crate="openssl"]' | head -n 1
deny.toml#bans.deny[crate="openssl"]: 3 values, as gens wrote them
```

```scrut
$ sed -i.bak '/^reason/d' listed/deny.toml && gens -C listed sync --keep
deny.toml#bans.deny[crate="openssl"].reason: conflict, deleted since gens wrote it; gens would write "use rustls", keyed default; --replace writes it again
[1]
```

A table `gens.ncl` no longer declares goes, and the one written by hand stays.

```scrut
$ sed -i.bak '/redb/d' listed/gens.ncl && gens -C listed sync --replace
deny.toml#bans.deny[crate="openssl"].reason: created "use rustls", keyed default
deny.toml#bans.deny[crate="redb"]: removed { crate = "redb" }, set in gens.ncl
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], set in gens.ncl
```

```scrut
$ grep crate listed/deny.toml
crate = "regex" # by hand
crate = "openssl"
```

A field the project adds to a table gens wrote stays the project's, and the table stays with it once
no package declares it.

```scrut
$ mkdir grown && echo 'let gens = import gens in { own.outputs."deny.toml".bans.deny | gens.Keyed "crate" = { atty = {}, redb.reason = "one writer" } }' > grown/gens.ncl && gens -C grown sync > /dev/null
```

```scrut
$ perl -pi -e 's/^crate = .*/$&\nversion = "1"/' grown/deny.toml && gens -C grown sync --check
```

```scrut
$ sed -i.bak 's/one writer/one opener/; s/atty = {}, //' grown/gens.ncl && gens -C grown sync && cat grown/deny.toml
deny.toml#bans.deny[crate="atty"]: released to the project, from no registry entry
deny.toml#bans.deny[crate="redb"].reason: "one writer" → "one opener", from no registry entry
[[bans.deny]]
crate = "atty"
version = "1"

[[bans.deny]]
crate = "redb"
version = "1"
reason = "one opener"
```

A table needs no value but its key, and two in the file sharing a key gens declares are a conflict.

```scrut
$ echo '[bans.deny.atty]' >> keyed/deny/deny.toml && gens -C listed sync
deny.toml#bans.deny[crate="atty"]: created { crate = "atty" }, keyed default
```

```scrut
$ gens -C listed trace 'deny.toml#bans.deny'
deny.toml#bans.deny: 4 values, as gens wrote them
  [crate="atty"]              = { crate = "atty" }     keyed default
  [crate="openssl"]           = { crate = "openssl" }  default, keyed deny/deny.toml:2
  [crate="openssl"].reason    = "use rustls"           default, keyed deny/deny.toml:3
  [crate="openssl"].wrappers  = ["native-tls"]         default, keyed deny/deny.toml:2
```

```scrut
$ printf '\n[[bans.deny]]\ncrate = "atty"\n' >> listed/deny.toml && gens -C listed sync
deny.toml#bans.deny[crate="atty"]: conflict, several entries share its key
[1]
```

A list frozen whole that turns into a keyed one hands its tables over, so the ones no longer
declared go with the same sync. The same holds for any value frozen whole and then declared in
parts.

```scrut
$ mkdir thawed && cat > thawed/gens.ncl <<'NCL'
> let gens = import gens in
> {
>   own.outputs."Cargo.toml" = {
>     bin = gens.freeze [{ name = "serve", path = "serve.rs" }, { name = "old" }],
>     features = gens.freeze { default = ["tls"], extra = [] },
>   },
> }
> NCL
```

```scrut
$ gens -C thawed sync
Cargo.toml#bin: created [{ name = "serve", path = "serve.rs" },…, from no registry entry
Cargo.toml#features: created { default = ["tls"], extra = [] }, from no registry entry
```

```scrut
$ cat > thawed/gens.ncl <<'NCL'
> let gens = import gens in
> {
>   own.outputs."Cargo.toml" = {
>     bin | gens.Keyed "name" = { serve.path = "serve.rs", work.path = "work.rs" },
>     features.default = ["tls"],
>   },
> }
> NCL
```

```scrut
$ gens -C thawed sync
Cargo.toml#bin[name="old"]: removed { name = "old" }, from no registry entry
Cargo.toml#bin[name="work"]: created { name = "work" }, from no registry entry
Cargo.toml#bin[name="work"].path: created "work.rs", from no registry entry
Cargo.toml#features.extra: removed [], from no registry entry
```

```scrut
$ gens -C thawed trace 'Cargo.toml#bin'
Cargo.toml#bin: 4 values, as gens wrote them
  [name="serve"]       = { name = "serve" }  from no registry entry
  [name="serve"].path  = "serve.rs"          from no registry entry
  [name="work"]        = { name = "work" }   from no registry entry
  [name="work"].path   = "work.rs"           from no registry entry
```

A comment beside a table in a data file goes with it, and two packages may each write tables of
one list.

```scrut
$ mkdir shared && cat > shared/tables.toml <<'TOML'
> [redb]
> # the store alone opens it
> reason = "one writer" # see STORE.md
> TOML
```

```scrut
$ cat > shared/gens.ncl <<'NCL'
> let gens = import gens in
> {
>   a.outputs."deny.toml".bans.deny | gens.Keyed "crate" = import "tables.toml",
>   b.outputs."deny.toml".bans.deny | gens.Keyed "crate" = { regex = {} },
> }
> NCL
```

```scrut
$ gens -C shared sync && cat shared/deny.toml
deny.toml#bans.deny[crate="redb"]: created { crate = "redb" }, from no registry entry
deny.toml#bans.deny[crate="redb"].reason: created "one writer", from no registry entry
deny.toml#bans.deny[crate="regex"]: created { crate = "regex" }, from no registry entry
[[bans.deny]]
crate = "redb"
# the store alone opens it
reason = "one writer" # see STORE.md

[[bans.deny]]
crate = "regex"
```

```scrut
$ sed -i.bak 's/{ regex = {} }/import "store.yaml"/' shared/gens.ncl && cat > shared/store.yaml <<'YAML'
> # the store's own database
> redb:
>   wrappers: [store]
> YAML
```

They may write one table too, each its own fields, and the comments of both go with it.

```scrut
$ gens -C shared sync && cat shared/deny.toml
deny.toml#bans.deny[crate="redb"].wrappers: created ["store"], from no registry entry
deny.toml#bans.deny[crate="regex"]: removed { crate = "regex" }, from no registry entry
# the store's own database
[[bans.deny]]
crate = "redb"
# the store alone opens it
reason = "one writer" # see STORE.md
wrappers = ["store"]
```

```scrut
$ cp -R shared left && sed -i.bak '/ b.outputs/d' shared/gens.ncl && gens -C shared sync && cat shared/deny.toml
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], from no registry entry
[[bans.deny]]
crate = "redb"
# the store alone opens it
reason = "one writer" # see STORE.md
```

The table stays for the package left, and goes with the last.

```scrut
$ sed -i.bak '/ a.outputs/d' left/gens.ncl && gens -C left sync && gens -C left trace deny.toml
deny.toml#bans.deny[crate="redb"].reason: removed "one writer", from no registry entry
deny.toml: 2 values, as gens wrote them
  created by gens; it goes once nothing gens wrote is left
  bans.deny[crate="redb"]           = { crate = "redb" }  from no registry entry
  bans.deny[crate="redb"].wrappers  = ["store"]           from no registry entry
```

```scrut
$ echo '{}' > left/gens.ncl && gens -C left sync && ls left
deny.toml#bans.deny[crate="redb"]: removed { crate = "redb" }, from no registry entry
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], from no registry entry
gens.ncl
gens.ncl.bak
store.yaml
tables.toml
```

A field has one package, and a list one field telling its tables apart.

```scrut
$ mkdir claimed && claim() { echo "let gens = import gens in { a.outputs.\"a.toml\".list | gens.Keyed \"id\" = $1, b.outputs.\"a.toml\".list | gens.Keyed \"$2\" = $3 }" > claimed/gens.ncl; gens -C claimed sync 2>&1; }
```

```scrut
$ claim '{ x.on = true }' id '{ x.on = true }'
error: a.toml#list[id="x"].on: written by b.outputs."a.toml".list.x.on and by a.outputs."a.toml".list.x.on as list[id="x"].on
[1]
```

```scrut
$ claim '{ x.on = true }' name '{ y.on = true }'
error: a.toml#list[name="y"]: written by b.outputs."a.toml".list.y and by a.outputs."a.toml".list.x as list[id="x"]
[1]
```

Each table takes the comments written inside it.

```scrut
$ mkdir noted && cat > noted/tables.toml <<'TOML'
> [redb]
> # the store alone opens it
> reason = "one writer"
> [regex]
> # slow to compile
> reason = "use memchr"
> TOML
```

```scrut
$ echo 'let gens = import gens in { own.outputs."deny.toml".bans.deny | gens.Keyed "crate" = import "tables.toml" }' > noted/gens.ncl && gens -C noted sync > /dev/null && cat noted/deny.toml
[[bans.deny]]
crate = "redb"
# the store alone opens it
reason = "one writer"

[[bans.deny]]
crate = "regex"
# slow to compile
reason = "use memchr"
```

A field of a table may hold such a list too, marked the same way, and gens owns each table in it
on its own.

```scrut
$ mkdir -p hooks/pre-commit linted && echo '{ name = "hooks", packages = { pre-commit = "pre-commit" } }' > hooks/gens.ncl
```

```scrut
$ cat > hooks/pre-commit/hooks.toml <<'TOML'
> ["https://ruff.test"]
> rev = "v0.14.0"
> [ "https://ruff.test".hooks.check ]
> args = ["--fix"]
> [ "https://ruff.test".hooks.format ]
> TOML
```

```scrut
$ cat > hooks/pre-commit/main.ncl <<'NCL'
> let gens = import gens in
> {
>   pre-commit =
>     gens.defaults { repos = import "hooks.toml" }
>     & {
>       repos
>         | { _ | { hooks | gens.Keyed "id" | optional, .. } }
>         | gens.Keyed "repo"
>         | optional,
>       outputs.".pre-commit-config.yaml" = { repos = pre-commit.repos },
>     },
> }
> NCL
```

```scrut
$ cat > linted/gens.ncl <<'NCL'
> let hooks = import hooks in
> { registries.hooks.path = "../hooks" }
> & hooks.pre-commit
> & { pre-commit.repos."https://ruff.test".hooks.format.stages = ["pre-push"] }
> NCL
```

```scrut
$ gens -C linted sync && cat linted/.pre-commit-config.yaml
.pre-commit-config.yaml#repos[repo="https://ruff.test"]: created {"repo": "https://ruff.test"}, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"]: created {"id": "check"}, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"].args: created ["--fix"], hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="format"]: created {"id": "format"}, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="format"].stages: created ["pre-push"], set in gens.ncl:4
.pre-commit-config.yaml#repos[repo="https://ruff.test"].rev: created "v0.14.0", hooks default
repos:
  - hooks:
      - args:
          - "--fix"
        id: check
      - id: format
        stages:
          - pre-push
    repo: "https://ruff.test"
    rev: v0.14.0
```

```scrut
$ gens -C linted trace '.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks'
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks: 4 values, as gens wrote them
  [repo="https://ruff.test"].hooks[id="check"]          = {"id": "check"}   default, hooks pre-commit/hooks.toml:4
  [repo="https://ruff.test"].hooks[id="check"].args     = ["--fix"]         default, hooks pre-commit/hooks.toml:4
  [repo="https://ruff.test"].hooks[id="format"]         = {"id": "format"}  hooks default
  [repo="https://ruff.test"].hooks[id="format"].stages  = ["pre-push"]      set in gens.ncl:4
```

The project adds a table to the inner list, or a field to one of its tables.

```scrut
$ cat > linted/.pre-commit-config.yaml <<'YAML'
> repos:
>   - repo: "https://ruff.test"
>     rev: v0.14.0
>     hooks:
>       - id: check
>         args:
>           - "--unsafe-fixes"
>         verbose: true
>       - id: mine # by hand
>       - id: format
>         stages:
>           - pre-push
> YAML
```

```scrut
$ gens -C linted sync --keep && grep -A3 check linted/gens.ncl
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"].args: kept in gens.ncl as pre-commit.repos."https://ruff.test".hooks.check.args
          check = {
            args = [
              "--unsafe-fixes",
            ],
```

```scrut
$ gens -C linted sync --check
```

What it added stays once the package drops the rest.

```scrut
$ sed -i.bak '/^& {/,$d; /hooks.pre-commit/d' linted/gens.ncl && gens -C linted sync && cat linted/.pre-commit-config.yaml
.pre-commit-config.yaml#repos[repo="https://ruff.test"]: released to the project, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"]: released to the project, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"].args: removed ["--unsafe-fixes"], set in gens.ncl
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="format"]: removed {"id": "format"}, hooks default
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="format"].stages: removed ["pre-push"], set in gens.ncl
.pre-commit-config.yaml#repos[repo="https://ruff.test"].rev: removed "v0.14.0", hooks default
repos:
  - repo: "https://ruff.test"
    hooks:
      - id: check
        verbose: true
      - id: mine # by hand
```

Every table of a list holds a field the same way: whole, or as a list keyed by one field. A list
further inside a field is part of its value.

```scrut
$ unlike() { mkdir -p unlike && echo "let gens = import gens in { own.outputs.\"a.toml\".list | gens.Keyed \"id\" = { a.of | gens.Keyed \"id\" = { x = {} }, $1 } }" > unlike/gens.ncl; gens -C unlike sync 2>&1; }
```

```scrut
$ unlike 'b.of = ["x"]'
error: a.toml#list.b.of: another table of the list holds this field marked otherwise; mark it gens.Keyed with one field in every table, or in none
[1]
```

```scrut
$ unlike 'b.of | gens.Keyed "name" = { x = {} }'
error: a.toml#list.b.of: another table of the list holds this field marked otherwise; mark it gens.Keyed with one field in every table, or in none
[1]
```

```scrut
$ unlike 'b.deep.of | gens.Keyed "id" = { x = {} }'
error: a.toml#list.b.deep.of: gens.Keyed marks no list inside a value written whole; write the list
[1]
```

What gens cannot write as such a list fails, naming the table: one whose own field contradicts its
key, a value that is no table, and a seeded one, since gens keeps every table of the list in sync.

```scrut
$ mkdir unlisted && refuse() { echo "let gens = import gens in { own.outputs.\"a.toml\".list | gens.Keyed \"id\" = $1 }" > unlisted/gens.ncl; gens -C unlisted sync 2>&1; }
```

```scrut
$ refuse '{ a.id = "b" }'
error: a.toml#list.a: the table is declared as "a", but its own field id holds another; leave the field out
[1]
```

```scrut
$ refuse '{ a = 1 }'
error: a.toml#list.a: gens.Keyed "id" marks a record of tables
[1]
```

```scrut
$ refuse '{ a.on | gens.Seed = true }'
error: a.toml#list.a: gens.Seed marks no table of a list marked gens.Keyed, nor a value in one; gens keeps each such table in sync
[1]
```

```scrut
$ refuse '[{ id = "a" }]'
error: a.toml#list: gens.Keyed "id" marks a record holding each table under its id; for a list as written, use gens.freeze
[1]
```

A list of tables without the mark is refused too, naming both ways to declare one.

```scrut
$ echo '{ own.outputs."a.toml".list = [{ id = "a" }] }' > unlisted/gens.ncl && gens -C unlisted sync 2>&1
error: a.toml#list: elements of a list of tables have no identity; declare them as a record marked gens.Keyed with the field that tells them apart, or use gens.freeze
[1]
```

So is a list of lists.

```scrut
$ echo '{ own.outputs."a.toml".list = [["a"]] }' > unlisted/gens.ncl && gens -C unlisted sync 2>&1
error: a.toml#list: elements of a list of tables have no identity; declare them as a record marked gens.Keyed with the field that tells them apart, or use gens.freeze
[1]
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

```scrut
$ for take in keep replace; do mkdir "agree-$take" && cp agree/gens.ncl agree/rustfmt.toml "agree-$take" && gens -C "agree-$take" sync "--$take" && gens -C "agree-$take" trace 'rustfmt.toml#max_width' | sed -n 2p; done
  adopted by gens as the file held it
  adopted by gens as the file held it
```

A list that holds an element several times holds it too:

```scrut
$ mkdir again && echo 'allow = ["MIT", "MIT"]' > again/deny.toml && echo '{ own.outputs."deny.toml".allow = ["MIT", "ISC"] }' > again/gens.ncl && gens -C again sync && cat again/deny.toml
deny.toml#allow[="ISC"]: created "ISC", from no registry entry
allow = ["MIT", "MIT", "ISC"]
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

A file the project links to is the project's, though it was not there before gens wrote it: it
stays once nothing gens writes is left in it.

```scrut
$ mkdir linked && ln -s shared.toml linked/rustfmt.toml && echo '{ local.outputs."rustfmt.toml".max_width = 100 }' > linked/gens.ncl && gens -C linked sync && cat linked/shared.toml
rustfmt.toml#max_width: created 100, from no registry entry
max_width = 100
```

```scrut
$ echo '{}' > linked/gens.ncl && gens -C linked sync && ls linked
rustfmt.toml#max_width: removed 100, from no registry entry
gens.ncl
rustfmt.toml
shared.toml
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
.loqui/hk/common.pkl: conflict, edited since gens wrote it; gens would write the package's version, common default; --merge merges it, --keep keeps it, --replace replaces it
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
gens.ncl
```

A file of values gens created goes with them, unless it holds something of the project's by then.

```scrut
$ mkdir outgrown && echo '{ own.outputs = { "gone.toml".x = 1, "noted.toml".x = 1, "ours.json".x = 1, "ours.toml".x = 1 } }' > outgrown/gens.ncl && gens -C outgrown sync
gone.toml#x: created 1, from no registry entry
noted.toml#x: created 1, from no registry entry
ours.json#x: created 1, from no registry entry
ours.toml#x: created 1, from no registry entry
```

```scrut
$ echo '# By hand.' >> outgrown/noted.toml && echo 'y = 2' >> outgrown/ours.toml && echo '{ "x": 1, "y": 2 }' > outgrown/ours.json && echo '{}' > outgrown/gens.ncl && gens -C outgrown sync
gone.toml#x: removed 1, from no registry entry
noted.toml#x: removed 1, from no registry entry
ours.json#x: removed 1, from no registry entry
ours.toml#x: removed 1, from no registry entry
```

```scrut
$ ls outgrown && cat outgrown/noted.toml outgrown/ours.json outgrown/ours.toml
gens.ncl
noted.toml
ours.json
ours.toml
# By hand.
{ "y": 2 }
y = 2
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
gens.ncl
```

An edited file keeps its edits under `--merge`, and takes what the package changes later.

```scrut
$ mkdir flows flowing && git -C flowing init -q && echo '{ ci = import "ci.ncl" }' > flows/main.ncl
```

```scrut
$ echo "{ ci.flow | default = import \"ci.yml\" as 'Text, ci.outputs.\"ci.yml\" = ci.flow }" > flows/ci.ncl
```

```scrut
$ printf 'name: ci\non: push\njobs:\n  test:\n    runs-on: linux\n' > flows/ci.yml
```

```scrut
$ cat > flowing/gens.ncl <<'NCL'
> let flows = import flows in
> { registries.flows.path = "../flows" } & flows.ci
> NCL
```

```scrut
$ gens -C flowing sync
ci.yml: created, flows default
```

```scrut
$ echo '    timeout-minutes: 5' >> flowing/ci.yml
```

```scrut
$ gens -C flowing sync
ci.yml: conflict, edited since gens wrote it; gens would write the package's version, flows default; --merge merges it, --keep keeps it, --replace replaces it
[1]
```

```scrut
$ gens -C flowing sync --merge
```

```scrut
$ gens -C flowing trace ci.yml
ci.yml, written whole
  the project's edits, merged with what gens writes
  default  flows ci.yml:1
  path     ci.flow, merged with the project's edits
```

```scrut
$ perl -pi -e 's/on: push/on: [push, pull_request]/' flows/ci.yml
```

```scrut
$ gens -C flowing sync --check
ci.yml: merged with the project's edits, flows default
[1]
```

```scrut
$ gens -C flowing trace ci.yml | sed -n 2p
  edited by the project; gens merges what the package changes into it
```

```scrut
$ gens -C flowing sync
ci.yml: merged with the project's edits, flows default
```

```scrut
$ cat flowing/ci.yml
name: ci
on: [push, pull_request]
jobs:
  test:
    runs-on: linux
    timeout-minutes: 5
```

```scrut
$ gens -C flowing sync --check
```

The state holds the text of the last merge, line by line.

```scrut
$ sed -n '/merged = /,/^ *],$/p' flowing/.gens/state.ncl
      merged = [
        "name: ci",
        "on: [push, pull_request]",
        "jobs:",
        "  test:",
        "    runs-on: linux",
        "",
      ],
```

A change to a line the project edited conflicts, and leaves the file alone.

```scrut
$ perl -pi -e 's/runs-on: linux/runs-on: macos/' flowing/ci.yml && perl -pi -e 's/runs-on: linux/runs-on: windows/' flows/ci.yml
```

```scrut
$ gens -C flowing sync
ci.yml: conflict, the package changes lines the project edited, flows default; --merge marks both versions in it, --replace replaces it
[1]
```

```scrut
$ gens -C flowing trace ci.yml | tail -1
  to mark both versions in the file, run gens sync --merge; to write the package's version, run gens sync --replace
```

`--merge` marks both versions in the file, which conflicts until the markers are gone.

```scrut
$ gens -C flowing sync --merge
ci.yml: merged with the project's edits, which overlap; resolve the marked lines, flows default
[1]
```

```scrut
$ cat flowing/ci.yml
name: ci
on: [push, pull_request]
jobs:
  test:
<<<<<<< ours
    runs-on: macos
    timeout-minutes: 5
||||||| original
    runs-on: linux
=======
    runs-on: windows
>>>>>>> theirs
```

```scrut
$ gens -C flowing sync --merge
ci.yml: conflict, it holds overlapping changes between markers; resolve them there
[1]
```

```scrut
$ perl -0pi -e 's/<<<<<<< ours\n(.*?)\|{7}.*>>>>>>> theirs\n/$1/s' flowing/ci.yml
```

```scrut
$ gens -C flowing sync
```

```scrut
$ tail -2 flowing/ci.yml
    runs-on: macos
    timeout-minutes: 5
```

`--replace` makes the file gens's again.

```scrut
$ gens -C flowing sync --replace
ci.yml: replaced, flows default
```

```scrut
$ gens -C flowing trace ci.yml | sed -n '2p;4p'
  as gens wrote it
  path     ci.flow, kept in sync
```

A file edited before the package changed merges from the version git's history holds.

```scrut
$ git -C flowing add ci.yml && git -C flowing commit -qm "Add the workflow"
```

```scrut
$ echo '    timeout-minutes: 5' >> flowing/ci.yml && git -C flowing commit -qam "Time out"
```

```scrut
$ perl -pi -e 's/name: ci/name: tests/' flows/ci.yml
```

```scrut
$ gens -C flowing sync --merge
ci.yml: merged with the project's edits, flows default
```

```scrut
$ cat flowing/ci.yml
name: tests
on: [push, pull_request]
jobs:
  test:
    runs-on: windows
    timeout-minutes: 5
```

A conflict over a value beside it stays under `--merge`; `--keep` settles that one, and the sync
merges the file.

```scrut
$ cat > flows/ci.ncl <<'NCL'
> {
>   ci.width | default = 100,
>   ci.flow | default = import "ci.yml" as 'Text,
>   ci.outputs = { "ci.yml" = ci.flow, "rustfmt.toml" = { max_width = ci.width } },
> }
> NCL
```

```scrut
$ gens -C flowing sync
rustfmt.toml#max_width: created 100, flows default
```

```scrut
$ perl -pi -e 's/100/90/' flowing/rustfmt.toml && perl -pi -e 's/name: tests/name: checks/' flows/ci.yml
```

```scrut
$ gens -C flowing sync --merge
ci.yml: merged with the project's edits, flows default
rustfmt.toml#max_width: conflict, edited to 90 since gens wrote it; gens would write 100, flows default; --keep keeps it, --replace replaces it
[1]
```

```scrut
$ head -1 flowing/ci.yml
name: tests
```

```scrut
$ gens -C flowing sync --keep
rustfmt.toml#max_width: kept in gens.ncl as ci.width
ci.yml: merged with the project's edits, flows default
```

```scrut
$ head -1 flowing/ci.yml
name: checks
```

A file that is no text does not merge.

```scrut
$ printf '\377' > flowing/ci.yml
```

```scrut
$ gens -C flowing sync
ci.yml: conflict, gens cannot merge it, since it is not UTF-8 text; --replace replaces it
[1]
```

A text git never held leaves nothing to merge from.

```scrut
$ gens -C flowing sync --replace
ci.yml: replaced, flows default
```

```scrut
$ echo '    timeout-minutes: 5' >> flowing/ci.yml && perl -pi -e 's/name: checks/name: verify/' flows/ci.yml
```

```scrut
$ gens -C flowing sync --merge
ci.yml: conflict, gens cannot merge it, since git's history lacks the text gens last wrote; gens sync names the other ways to settle it
[1]
```

A merged file no package writes any more is the project's.

```scrut
$ perl -pi -e 's/name: verify/name: checks/' flows/ci.yml && gens -C flowing sync --merge
```

```scrut
$ echo '{}' > flowing/gens.ncl
```

```scrut
$ gens -C flowing sync
ci.yml: released to the project, flows default
rustfmt.toml#max_width: removed 90, set in gens.ncl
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

A value the project has to set has no default, and `gens trace` says so.

```scrut
$ mkdir owners paged && cat > owners/main.ncl <<'NCL'
> { page = { page = {
>   team | String,
>   dir | default = "teams",
>   tags | default = ["core"],
>   notice | default = "internal\n",
>   outputs = {
>     "owners.json" = { team = page.team, link = "/%{page.dir}/%{page.team}", tags = page.tags },
>     "notice.txt" = page.notice,
>   },
> } } }
> NCL
```

```scrut
$ cat > paged/gens.ncl <<'NCL'
> let owners = import owners in
> { registries.owners.path = "../owners" }
> & owners.page
> & { page = { team = "storage", dir = "groups", notice = "public\n" } }
> NCL
```

```scrut
$ gens -C paged sync
notice.txt: created, set in gens.ncl:4
owners.json#link: created "/groups/storage", set through the package, from values the project sets
owners.json#tags[="core"]: created "core", owners default
owners.json#team: created "storage", set in gens.ncl:4
```

```scrut
$ gens -C paged trace 'owners.json#team'
owners.json#team = "storage"
  as gens wrote it
  set in   gens.ncl:4
  default  none, an input the project sets; owners
  path     page.team, kept in sync
```

The default of a list's element, or of a file written whole, is the place alone.

```scrut
$ gens -C paged trace 'owners.json#tags[="core"]'
owners.json#tags[="core"] = "core"
  as gens wrote it
  default  owners main.ncl:4
  path     page.tags, kept in sync
```

```scrut
$ gens -C paged trace notice.txt
notice.txt, written whole
  as gens wrote it
  set in   gens.ncl:4
  default  owners main.ncl:5
  path     page.notice, kept in sync
```

```scrut
$ perl -pi -e 's/public/open/' paged/gens.ncl && gens -C paged sync
notice.txt: replaced, set in gens.ncl:4
```

A value the package computes from several the project sets has no single path to override, so an
edit to it is kept by changing those.

```scrut
$ sed 's|/groups/|/teams/|' paged/owners.json > edited.json && mv edited.json paged/owners.json
```

```scrut
$ gens -C paged trace 'owners.json#link'
owners.json#link = "/teams/storage"
  edited to "/teams/storage" since gens wrote it; gens would write "/groups/storage"
  set by   the package, from values the project sets
  default  "/teams/storage", owners main.ncl:7
  path     page.outputs."owners.json".link, kept in sync
  to keep "/teams/storage", change the values gens.ncl sets that the package computes it from; to write "/groups/storage", run gens sync --replace
```

With a project that does not evaluate, the last sync's record still tells who set the value.

```scrut
$ echo '& {' >> paged/gens.ncl && gens -C paged trace 'owners.json#team' | grep 'set in'
  set in  gens.ncl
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

An output written under its path, `outputs."strict.toml" = …`, is held to the same.

```scrut
$ cat > strict/strict.ncl <<'NCL'
> let gens = import gens in
> {
>   strict.size | default = 1,
>   strict.outputs."strict.toml" = { size = strict.size },
>   strict.outputs."NOTES.md" | gens.Seed = "Notes.\n",
>   strict.outputs."tier.toml".tier = "free",
> }
> NCL
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.outputs."tier.toml".tier is a constant; declare it as a package field `| default` and route it
[1]
```

Its values trace to the package fields they route, which `--keep` writes back to.

```scrut
$ mkdir routed && cp own/gens.ncl routed/ && cat > strict/strict.ncl <<'NCL'
> {
>   strict.size | default = 1,
>   strict.tier | default = "free",
>   strict.outputs."strict.toml" = { size = strict.size },
>   strict.outputs."tier.toml".tier = strict.tier,
> }
> NCL
```

```scrut
$ gens -C routed sync
strict.toml#size: created 1, strict default
tier.toml#tier: created "free", strict default
```

```scrut
$ gens -C routed trace 'strict.toml#size' | tail -1
  path     strict.size, kept in sync
```

```scrut
$ gens -C routed trace 'tier.toml#tier' | tail -1
  path     strict.tier, kept in sync
```

```scrut
$ perl -pi -e 's/1/2/' routed/strict.toml
```

```scrut
$ gens -C routed sync --keep
strict.toml#size: kept in gens.ncl as strict.size
```

```scrut
$ gens -C routed sync --check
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

## A write that fails

A sync stops at the first file it cannot write, names it, and records what it wrote before, so
the next sync goes on from there. In `stopped`, `out` is a link to nowhere: gens can make no
directory of it.

```scrut
$ mkdir kit stopped && ln -s nowhere stopped/out
```

```scrut
$ cat > kit/main.ncl <<'NCL'
> {
>   kit = {
>     kit = { size | default = 1, note | default = "hi\n" },
>     kit.outputs = { "a.toml" = { x = kit.size }, "out/b.txt" = kit.note },
>   },
> }
> NCL
```

```scrut
$ cat > stopped/gens.ncl <<'NCL'
> let kit = import kit in
> { registries.kit.path = "../kit" }
> & kit.kit
> NCL
```

```scrut
$ gens -C stopped sync 2>&1
error: out/b.txt: File exists (os error 17)
[1]
```

```scrut
$ cat stopped/a.toml
x = 1
```

```scrut
$ rm stopped/out && gens -C stopped sync
out/b.txt: created, kit default
```

```scrut
$ perl -pi -e 's/default = 1/default = 2/' kit/main.ncl
```

```scrut
$ gens -C stopped sync
a.toml#x: 1 → 2, kit default
```

The file gens keeps its record in is named too.

```scrut
$ mkdir forgetful && cp stopped/gens.ncl forgetful && ln -s nowhere forgetful/.gens
```

```scrut
$ gens -C forgetful sync 2>&1
error: .gens/state.ncl: File exists (os error 17)
[1]
```

A file the sync did not get to keeps its last record: here `in/c.txt` comes before `out/b.txt`.

```scrut
$ ln -s nowhere stopped/in && cat > kit/main.ncl <<'NCL'
> {
>   kit = {
>     kit = { size | default = 3, note | default = "bye\n" },
>     kit.outputs = {
>       "a.toml" = { x = kit.size },
>       "in/c.txt" = kit.note,
>       "out/b.txt" = kit.note,
>       "z.toml" = { x = kit.size },
>     },
>   },
> }
> NCL
```

```scrut
$ gens -C stopped sync 2>&1
error: in/c.txt: File exists (os error 17)
[1]
```

```scrut
$ cat stopped/a.toml stopped/out/b.txt stopped/z.toml
x = 3
hi
x = 3
```

```scrut
$ rm stopped/in && gens -C stopped sync
in/c.txt: created, kit default
out/b.txt: replaced, kit default
```

So it is with a file gens writes values into. The new one's name is so long that no file can be
written beside it.

```scrut
$ long="n$(printf '%0244d' 0).toml" && cat > kit/main.ncl <<NCL
> {
>   kit = {
>     kit = { size | default = 4, note | default = "ciao\n" },
>     kit.outputs = {
>       "a.toml" = { x = kit.size },
>       "in/c.txt" = kit.note,
>       "$long" = { x = kit.size },
>       "z.toml" = { x = kit.size },
>     },
>   },
> }
> NCL
```

```scrut
$ (set -o pipefail; gens -C stopped sync 2>&1 | sed "s/$long/LONG/")
error: LONG: File name too long \(os error \d+\) (regex)
[1]
```

```scrut
$ cat stopped/a.toml stopped/in/c.txt stopped/out/b.txt stopped/z.toml
x = 4
bye
bye
x = 3
```

```scrut
$ grep -v "$long" kit/main.ncl > kit/short.ncl && mv kit/short.ncl kit/main.ncl
```

```scrut
$ gens -C stopped sync
in/c.txt: replaced, kit default
out/b.txt: removed, kit default
z.toml#x: 3 → 4, kit default
```

A `gens sync --keep` or `gens init` that stops so leaves its change of `gens.ncl`: what gens
recorded is declared there, so the next sync leaves the project's values alone.

```scrut
$ mkdir suite keeping adopting && echo '{ name = "suite" }' > suite/gens.ncl
```

```scrut
$ cat > suite/main.ncl <<'NCL'
> { suite = { suite.size | default = 1, suite.outputs = { "a.toml" = { x = suite.size } } } }
> NCL
```

```scrut
$ gens -C keeping init suite --path ../suite | tail -n 1
a.toml#x: created 1, suite default
```

```scrut
$ echo 'x = 9' > keeping/a.toml && echo 'x = 1' > adopting/a.toml
```

```scrut
$ ln -s nowhere keeping/in && ln -s nowhere adopting/in && cat > suite/main.ncl <<'NCL'
> {
>   suite = {
>     suite = { size | default = 1, note | default = "hi\n" },
>     suite.outputs = { "a.toml" = { x = suite.size }, "in/c.txt" = suite.note },
>   },
> }
> NCL
```

```scrut
$ gens -C keeping sync --keep 2>&1
error: in/c.txt: File exists (os error 17)
gens.ncl keeps the change; `gens sync --keep` finishes it
[1]
```

```scrut
$ gens -C adopting init suite --path ../suite --adopt 2>&1
error: in/c.txt: File exists (os error 17)
gens.ncl keeps the change; `gens sync --adopt` finishes it
[1]
```

```scrut
$ rm keeping/in adopting/in && gens -C keeping sync && gens -C adopting sync
in/c.txt: created, suite default
in/c.txt: created, suite default
```

```scrut
$ cat keeping/a.toml adopting/a.toml
x = 9
x = 1
```

A sync that recorded nothing leaves nothing to declare, and `gens.ncl` goes back.

```scrut
$ mkdir memo bare && ln -s nowhere bare/in && echo '{ name = "memo" }' > memo/gens.ncl
```

```scrut
$ cat > memo/main.ncl <<'NCL'
> { memo = { memo.note | default = "hi\n", memo.outputs = { "in/c.txt" = memo.note } } }
> NCL
```

```scrut
$ gens -C bare init memo --path ../memo 2>&1
error: in/c.txt: File exists (os error 17)
gens.ncl is left as it was
[1]
```

```scrut
$ ls -A bare
in
```

A file whose values are to be settled but cannot be read is named as well: here it is a directory.

```scrut
$ mkdir -p unreadable/a.toml && echo '{ own.outputs."a.toml".x = 1 }' > unreadable/gens.ncl && gens -C unreadable sync --adopt 2>&1
error: cannot read */unreadable/a.toml (glob)
[1]
```

## A value that cannot be kept beside others that can

`--keep` records each value it sets in `gens.ncl`, also when another conflicts that no override
reaches. It writes no file then: `z.toml` waits for the sync that settles them all.

```scrut
$ mkdir studio partial && echo '{ name = "studio" }' > studio/gens.ncl
```

```scrut
$ cat > studio/main.ncl <<'NCL'
> {
>   studio = {
>     studio = { size | default = 1, name | default = "ada", note | default = "hi\n" },
>     studio.outputs = {
>       "a.toml" = { x = studio.size },
>       "b.toml" = { y = std.string.uppercase studio.name },
>       "n.txt" = studio.note,
>       "z.toml" = { x = studio.size },
>     },
>   },
> }
> NCL
```

```scrut
$ gens -C partial init studio --path ../studio | grep -c ': created'
5
```

```scrut
$ echo 'x = 9' > partial/a.toml && echo 'y = "mine"' > partial/b.toml && echo bye > partial/n.txt
```

```scrut
$ gens -C partial sync --keep
a.toml#x: kept in gens.ncl as studio.size
n.txt: kept in gens.ncl as studio.note
b.toml#y: conflict, edited to "mine" since gens wrote it; gens would write "ADA", studio default; set studio.name to keep it, --replace replaces it
z.toml#x: 1 → 9, set in gens.ncl:14
[1]
```

```scrut
$ cat partial/a.toml partial/b.toml partial/n.txt partial/z.toml
x = 9
y = "mine"
bye
x = 1
```

What `gens.ncl` sets is gens's from then on, and changes with it.

```scrut
$ echo 'y = "ADA"' > partial/b.toml && perl -pi -e 's/size = 9/size = 8/; s/bye/ciao/' partial/gens.ncl
```

```scrut
$ gens -C partial sync
a.toml#x: 9 → 8, set in gens.ncl:14
n.txt: replaced, set in gens.ncl:13
z.toml#x: 1 → 8, set in gens.ncl:14
```

## A git registry

A git registry is fetched into a store every project shares, one read-only directory per
commit under the user's cache, and pinned to its commit in `gens.lock`. The project keeps only
the lock and `.gens/state.ncl`. gens's core library is no git registry: every gens holds its own.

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

The store holds one directory per commit, here loqui's head, and the core library this gens holds
itself, written there to be imported.

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources"
[0-9a-f]{40} (regex)
gens-[0-9.]+-[0-9a-f]{16} (regex)
```

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources/$(git -C loqui-git rev-parse HEAD)"
gens.ncl
packages
```

```scrut
$ ls "$XDG_CACHE_HOME/gens/sources/gens-$version-"*
facts
facts.ncl
host.ncl
layouts
main.ncl
```

The lock pins the git registries alone; the core library comes with gens.

```scrut
$ cat fetched/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    loqui = {
      git = "*/loqui-git", (glob)
      commit = "[0-9a-f]{40}", (regex)
    },
  },
}
```

```scrut
$ grep -c "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
1
```

A lock an older gens wrote pins the core library too; the next sync drops that pin, once, and
changes nothing else.

```scrut
$ cp fetched/gens.lock current.lock && perl -0pi -e 's/(  registries = \{\n)/$1    gens = {\n      git = "https:\/\/github.com\/srnnkls\/gens",\n      tag = "v0.2.3",\n      dir = "core",\n      commit = "04581cb397e8a2a5c6ee52b7004d2c2f3f7fe9a1",\n    },\n/' fetched/gens.lock && grep -c 'dir = "core"' fetched/gens.lock
1
```

```scrut
$ gens -C fetched sync && cmp fetched/gens.lock current.lock
```

```scrut
$ gens -C fetched sync --check
```

`gens.ncl` names the oldest gens the project allows, as `gens init` writes it: an older project
syncs with a newer gens unchanged.

```scrut
$ perl -0pi -e 's/\{ registries/{ gens = "0.1", registries/' fetched/gens.ncl && gens -C fetched sync && cmp fetched/gens.lock current.lock
```

A project allowing only a newer gens is refused, writing nothing, and names the gens to install.

```scrut
$ cp fetched/Cargo.toml Cargo.toml.keep && perl -pi -e 's/gens = "0.1"/gens = "99.0.1"/' fetched/gens.ncl && gens -C fetched sync 2>&1
error: this project needs gens >= 99.0.1, and this is gens *; install it, e.g. mise use -g github:srnnkls/gens@99.0.1 (glob)
[1]
```

```scrut
$ cmp fetched/gens.lock current.lock && cmp fetched/Cargo.toml Cargo.toml.keep
```

```scrut
$ perl -pi -e 's/gens = "99.0.1", //' fetched/gens.ncl && gens -C fetched sync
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
loqui: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

```scrut
$ gens -C fetched sync
Cargo.toml#profile.release.lto: "thin" → "fat", loqui default
```

loqui moves to its new head.

```scrut
$ grep -c "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
1
```

The core library is no registry to update.

```scrut
$ cp fetched/gens.lock updated.lock && gens -C fetched update gens 2>&1
error: gens.ncl declares no git registry gens
[1]
```

```scrut
$ cmp fetched/gens.lock updated.lock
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
error: registry loqui is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ mv gens.lock.keep fetched/gens.lock
```

A damaged pin is refused with the entry to delete, and nothing is fetched in its place.

```scrut
$ cp fetched/gens.lock gens.lock.keep && perl -pi -e 's/(commit = "[0-9a-f]{7})[0-9a-f]+/$1/' fetched/gens.lock && cp fetched/gens.lock damaged.lock
```

```scrut
$ gens -C fetched sync 2>&1
error: gens\.lock: registry loqui: `[0-9a-f]{7}` is not a commit id, 40 or 64 hex digits; delete its entry there, and a sync pins it anew (regex)
[1]
```

```scrut
$ cmp fetched/gens.lock damaged.lock
```

```scrut
$ perl -0pi -e 's/ *loqui = \{.*?\},\n//s' fetched/gens.lock && gens -C fetched sync && cmp fetched/gens.lock gens.lock.keep
```

A `rev` is a commit's full id.

```scrut
$ cp fetched/gens.ncl gens.ncl.keep && perl -pi -e 's/(registries\.loqui)\.git = (".*?")/$1 = { git = $2, rev = "main" }/' fetched/gens.ncl && gens -C fetched sync 2>&1
error: registry loqui: `main` is not a commit id, 40 or 64 hex digits
[1]
```

```scrut
$ perl -pi -e "s/rev = \"main\"/rev = \"$(git -C loqui-git rev-parse HEAD)\"/" fetched/gens.ncl && gens -C fetched sync && grep -c "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
2
```

```scrut
$ mv gens.ncl.keep fetched/gens.ncl && gens -C fetched sync && cmp fetched/gens.lock gens.lock.keep
```

## A version range

`version` takes the newest tag in a range of versions, `X.Y.Z` or `vX.Y.Z`, read as Cargo reads
one. The `screws` registry tags its releases:

```scrut
$ mkdir screws fixed && echo '{ screws = { screws = { size | default = 1, outputs."screws.toml" = { size = screws.size } } } }' > screws/main.ncl
```

```scrut
$ release() { git -C screws commit -qam "$1" && git -C screws tag "$1"; }; resize() { perl -pi -e "s/size \| default = \d+/size | default = $1/" screws/main.ncl; }
```

```scrut
$ git -C screws init -q -b main && git -C screws add . && release v0.1.0 && git -C screws tag v0.9 && git -C screws tag nightly
```

```scrut
$ cat > fixed/gens.ncl <<NCL
> let screws = import screws in
> { registries.screws = { git = "$PWD/screws", version = "0.1" } }
> & screws.screws
> NCL
```

```scrut
$ gens -C fixed sync
screws.toml#size: created 1, screws default
```

The lock records the range, the tag it picked and the tag's commit.

```scrut
$ sed -n '/registries/,$p' fixed/gens.lock
  registries = {
    screws = {
      git = "*/screws", (glob)
      version = "0.1",
      tag = "v0.1.0",
      commit = "[0-9a-f]{40}", (regex)
    },
  },
}
```

A sync keeps the pin when the registry releases again; `update` takes the newest tag in the range,
by version and not by date, and names both, with the newest version outside the range.

```scrut
$ resize 10 && release v0.1.10 && resize 9 && release v0.1.9 && resize 20 && release v0.2.0 && resize 11 && release v0.1.11-rc.1
```

```scrut
$ cp fixed/gens.lock first.lock && gens -C fixed sync && cmp fixed/gens.lock first.lock
```

```scrut
$ gens -C fixed update
screws: [0-9a-f]{7} \(v0\.1\.0\) → [0-9a-f]{7} \(v0\.1\.10\); v0\.2\.0 is available (regex)
```

```scrut
$ gens -C fixed sync && gens -C fixed update
screws.toml#size: 1 → 10, screws default
screws: [0-9a-f]{7} \(v0\.1\.10\) is current; v0\.2\.0 is available (regex)
```

A range edited to one that still allows the tag keeps the pin, and the lock takes the new range.

```scrut
$ perl -pi -e 's/version = "0.1"/version = ">=0.1, <0.3"/' fixed/gens.ncl && gens -C fixed sync --check && gens -C fixed sync && grep -E 'version|tag' fixed/gens.lock
      version = ">=0.1, <0.3",
      tag = "v0.1.10",
```

One that does not is resolved again, which a check never does.

```scrut
$ perl -pi -e 's/version = ".*?"/version = "0.2"/' fixed/gens.ncl && gens -C fixed sync --check 2>&1
error: registry screws is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ gens -C fixed sync && grep -E 'version|tag' fixed/gens.lock
screws.toml#size: 10 → 20, screws default
      version = "0.2",
      tag = "v0.2.0",
```

A range no tag matches leaves the lock alone and names the newest version there is.

```scrut
$ cp fixed/gens.lock second.lock && cp fixed/gens.ncl fixed.keep && perl -pi -e 's/version = "0.2"/version = "0.3"/' fixed/gens.ncl && gens -C fixed sync 2>&1
error: registry screws: source screws: no version tag matches `0.3`; the newest is v0.2.0
[1]
```

```scrut
$ cmp fixed/gens.lock second.lock
```

A tag and a range are two revisions, even where the range picks that tag.

```scrut
$ perl -pi -e 's/version = "0.3"/tag = "v0.2.0"/' fixed/gens.ncl && gens -C fixed sync --check 2>&1
error: registry screws is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ gens -C fixed sync && grep -E 'version|tag' fixed/gens.lock
      tag = "v0.2.0",
```

An update names a newer version beside a tag too, and none beside a branch or a tag that names no
version.

```scrut
$ mkdir old && cp fixed/gens.ncl old/ && for revision in 'tag = "v0.1.0"' 'tag = "nightly"' 'branch = "main"' 'tag = "v0.2.0"'; do perl -pi -e "s/(tag|branch) = \".*?\"/$revision/" old/gens.ncl && gens -C old sync >/dev/null && gens -C old update; done
screws: [0-9a-f]{7} is current; v0\.2\.0 is available (regex)
screws: [0-9a-f]{7} is current (regex)
screws: [0-9a-f]{7} is current (regex)
screws: [0-9a-f]{7} is current (regex)
```

A registry is declared at one revision, and a range is written as in Cargo.

```scrut
$ perl -pi -e 's/tag = /version = "0.2", tag = /' fixed/gens.ncl && gens -C fixed sync 2>&1
error: registry screws: set one of `branch`, `tag`, `rev` and `version`
[1]
```

```scrut
$ perl -pi -e 's/version = "0.2", tag = "v0.2.0"/version = "0.1 <0.3"/' fixed/gens.ncl && gens -C fixed sync 2>&1
error: registry screws: `0.1 <0.3` is not a version range, as in "0.3" or ">=0.2, <0.4": expected comma after minor version number, found '<'
[1]
```

```scrut
$ mv fixed.keep fixed/gens.ncl && gens -C fixed sync && cmp fixed/gens.lock second.lock
```

A registry's manifest takes a range for a registry it imports, and the project's lock pins its tag
too.

```scrut
$ mkdir drill box && echo "{ registries.screws = { git = \"$PWD/screws\", version = \"0.1\" } }" > drill/gens.ncl
```

```scrut
$ echo 'let screws = import screws in { drill = { drill = { size | default = screws.screws.screws.size, outputs."drill.toml" = { size = drill.size } } } }' > drill/main.ncl
```

```scrut
$ cat > box/gens.ncl <<NCL
> let drill = import drill in
> { registries.drill.path = "../drill" }
> & drill.drill
> NCL
```

```scrut
$ gens -C box sync && grep -E 'screws|version|tag' box/gens.lock
drill.toml#size: created 10, drill default
    "drill/screws" = {
      git = "*/screws", (glob)
      version = "0.1",
      tag = "v0.1.10",
```

Only the registry declaring it can take a newer version, so an update of the project names none.

```scrut
$ gens -C box update
drill/screws: [0-9a-f]{7} \(v0\.1\.10\) is current (regex)
```

Registries importing one source in different ranges share the newest version in all of them, here
v0.1.10 though `axe` alone would take v0.2.0.

```scrut
$ mkdir axe bench && echo "{ registries.screws = { git = \"$PWD/screws\", version = \">=0.1, <0.3\" } }" > axe/gens.ncl && sed 's/drill/axe/g' drill/main.ncl > axe/main.ncl
```

```scrut
$ cat > bench/gens.ncl <<NCL
> let axe = import axe in
> let drill = import drill in
> { registries = { axe.path = "../axe", drill.path = "../drill" } }
> & axe.axe
> & drill.drill
> NCL
```

```scrut
$ gens -C bench sync && grep -E 'axe/|version|tag' bench/gens.lock
axe.toml#size: created 10, axe default
drill.toml#size: created 10, drill default
    "axe/screws" = {
      version = ">=0.1, <0.3",
      tag = "v0.1.10",
```

```scrut
$ cp bench/gens.lock bench.lock && gens -C bench sync --check && gens -C bench update && cmp bench/gens.lock bench.lock
axe/screws: [0-9a-f]{7} \(v0\.1\.10\) is current (regex)
```

Ranges that share no version conflict, until `gens.ncl` declares the source.

```scrut
$ perl -pi -e 's/version = ".*?"/version = "0.2"/' axe/gens.ncl && gens -C bench sync 2>&1
error: registries axe/screws (version 0.2) and drill/screws (version 0.1) import one source, and none of its versions fits them all
[1]
```

```scrut
$ cmp bench/gens.lock bench.lock && perl -pi -e "s{axe.path}{screws = { git = \"$PWD/screws\", version = \"0.2\" }, axe.path}" bench/gens.ncl && gens -C bench sync
axe.toml#size: 10 → 20, axe default
drill.toml#size: 10 → 20, drill default
```

## A registry's own registries

A registry's manifest, its `gens.ncl`, declares the registries it imports under names of its
own, in every file of the registry, and the oldest gens it works with. A `path` there is relative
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

`gens.min_version` is the oldest gens the project and its registries allow, the newest `gens`
they name, as written, so a package can install a gens that reads the project; `gens.needs`
is its name in gens 0.3.0.

```scrut
$ mkdir -p needy/registry needy/project && echo '{ gens = "0.1" }' > needy/registry/gens.ncl
```

```scrut
$ echo 'let gens = import gens in { ci = { ci = { min_version | default = gens.min_version, needs | default = gens.needs, outputs = { "ci.toml" = { gens = ci.min_version, needs = ci.needs } } } } }' > needy/registry/main.ncl
```

```scrut
$ cat > needy/project/gens.ncl <<'NCL'
> let needy = import needy in
> { registries.needy.path = "../registry" }
> & needy.ci
> NCL
```

```scrut
$ gens -C needy/project sync
ci.toml#gens: created "0.1", needy default
ci.toml#needs: created "0.1", needy default
```

```scrut
$ perl -pi -e 's/\{ registries/{ gens = "0.2", registries/' needy/project/gens.ncl && gens -C needy/project sync
ci.toml#gens: "0.1" → "0.2", needy default
ci.toml#needs: "0.1" → "0.2", needy default
```

A registry needing a newer gens is refused, and so is one declaring gens's core library, `gens`, itself.

```scrut
$ echo '{ gens = "99.0" }' > extra/gens.ncl
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra needs gens >= 99.0, and this is gens *; install it, e.g. mise use -g github:srnnkls/gens@99.0 (glob)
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

## A git registry's own git registry

A registry's manifest declares a git registry as `gens.ncl` does. Here `bolts` takes a size from
`threads`, each in a repository of its own.

```scrut
$ mkdir threads bolts shelf && echo '{ size = 4 }' > threads/main.ncl
```

```scrut
$ git -C threads init -q -b main && git -C threads add . && git -C threads commit -qm threads && git -C threads tag v1
```

```scrut
$ echo "{ registries.threads.git = \"$PWD/threads\" }" > bolts/gens.ncl
```

```scrut
$ echo 'let threads = import threads in { bolts = { bolts = { size | default = threads.size, outputs = { "bolts.toml" = { size = bolts.size } } } } }' > bolts/main.ncl
```

```scrut
$ git -C bolts init -q -b main && git -C bolts add . && git -C bolts commit -qm bolts
```

```scrut
$ cat > shelf/gens.ncl <<NCL
> let bolts = import bolts in
> { registries.bolts.git = "$PWD/bolts" }
> & bolts.bolts
> NCL
```

```scrut
$ gens -C shelf sync
bolts.toml#size: created 4, bolts default
```

The lock pins it under the path of names leading to it.

```scrut
$ sed -n '/registries/,$p' shelf/gens.lock
  registries = {
    bolts = {
      git = "*/bolts", (glob)
      commit = "[0-9a-f]{40}", (regex)
    },
    "bolts/threads" = {
      git = "*/threads", (glob)
      commit = "[0-9a-f]{40}", (regex)
    },
  },
}
```

```scrut
$ gens -C shelf sync --check
```

A sync keeps that pin too, and updating `bolts` moves the pins of the registries it imports.

```scrut
$ echo '{ size = 5 }' > threads/main.ncl && git -C threads commit -qam wider && gens -C shelf sync
```

```scrut
$ gens -C shelf update bolts
bolts: [0-9a-f]{7} is current (regex)
bolts/threads: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

```scrut
$ gens -C shelf sync
bolts.toml#size: 4 → 5, bolts default
```

One source is fetched once, so two registries asking for it at different revisions conflict.

```scrut
$ mkdir nuts rack && echo "{ registries.threads = { git = \"$PWD/threads\", tag = \"v1\" } }" > nuts/gens.ncl
```

```scrut
$ sed 's/bolts/nuts/g' bolts/main.ncl > nuts/main.ncl
```

```scrut
$ cat > rack/gens.ncl <<NCL
> let bolts = import bolts in
> let nuts = import nuts in
> { registries = { bolts.git = "$PWD/bolts", nuts.path = "../nuts" } }
> & bolts.bolts
> & nuts.nuts
> NCL
```

```scrut
$ gens -C rack sync 2>&1
error: registries bolts/threads and nuts/threads are one source at different revisions, the default branch and tag v1
[1]
```

A registry `gens.ncl` declares serves every registry importing its source.

```scrut
$ perl -pi -e "s{nuts.path}{threads = { git = \"$PWD/threads\", tag = \"v1\" }, nuts.path}" rack/gens.ncl && gens -C rack sync
bolts.toml#size: created 4, bolts default
nuts.toml#size: created 4, nuts default
```

```scrut
$ grep -E '^    [^ }]' rack/gens.lock
    bolts = {
    threads = {
```

Two registries may import each other.

```scrut
$ echo "{ registries.bolts.git = \"$PWD/bolts\" }" > threads/gens.ncl && git -C threads add gens.ncl && git -C threads commit -qm bolts
```

```scrut
$ gens -C shelf update && gens -C shelf sync
bolts: [0-9a-f]{7} is current (regex)
bolts/threads: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

A `path` in a git registry stays inside its repository.

```scrut
$ echo '{ registries.nuts.path = "../nuts" }' > threads/gens.ncl && git -C threads commit -qam nuts && gens -C shelf update 2>&1
error: registry bolts/threads/nuts: `path` leaves the repository; a `git` registry names another
[1]
```

One directory of a repository is one registry, however its path is written and however deep the
registries importing it lie.

```scrut
$ mkdir -p bins/in/two trays && echo '{ size = 4 }' > bins/in/two/main.ncl && git -C bins init -q -b main && git -C bins add . && git -C bins commit -qm bins
```

```scrut
$ for tray in low mid top; do mkdir -p trays/$tray/base && echo "{ registries.base.path = \"base\" }" > trays/$tray/gens.ncl && echo "let base = import base in { $tray = { $tray = { size | default = base.size, outputs = { \"$tray.toml\" = { size = $tray.size } } } } }" > trays/$tray/main.ncl && echo 'let bins = import bins in { size = bins.size }' > trays/$tray/base/main.ncl && echo "{ registries.bins = { git = \"$PWD/bins\", dir = \"in//two\" } }" > trays/$tray/base/gens.ncl; done
```

```scrut
$ echo "{ registries.base = { git = \"$PWD/bins\", dir = \"in/two\" } }" > trays/low/gens.ncl
```

```scrut
$ cat > trays/gens.ncl <<NCL
> let low = import low in
> let mid = import mid in
> let top = import top in
> { registries = { low.path = "low", mid.path = "mid", top.path = "top" } }
> & low.low & mid.mid & top.top
> NCL
```

```scrut
$ gens -C trays sync && gens -C trays sync --check
low.toml#size: created 4, low default
mid.toml#size: created 4, mid default
top.toml#size: created 4, top default
```

So two revisions of it conflict, whatever the spelling.

```scrut
$ perl -pi -e 's{dir = }{tag = "v1", dir = }' trays/top/base/gens.ncl && gens -C trays sync 2>&1
error: registries low/base and top/base/bins are one source at different revisions, the default branch and tag v1
[1]
```

A pin holds for every spelling, and the lock keeps the one it was written with.

```scrut
$ mkdir tray && echo "{ registries.bins = { git = \"$PWD/bins\", dir = \"in//two\" } }" > tray/gens.ncl && gens -C tray sync && cp tray/gens.lock tray/first.lock && grep dir tray/gens.lock
      dir = "in//two",
```

```scrut
$ echo '{ size = 5 }' > bins/in/two/main.ncl && git -C bins commit -qam wider && gens -C tray sync --check && gens -C tray sync && cmp tray/gens.lock tray/first.lock
```

```scrut
$ perl -pi -e 's{in//two}{in/two}' tray/gens.ncl && gens -C tray sync --check && cmp tray/gens.lock tray/first.lock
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

## A package written whole

A package whose data is a file's whole content names itself in `outputs`. Its `inputs` and `outputs`
stay out of the file, which holds a field of those names only below the top.

```scrut
$ mkdir -p itself/tools/ruff && echo '{ name = "tools", packages.ruff = "ruff" }' > itself/tools/gens.ncl
```

```scrut
$ cat > itself/tools/ruff/main.ncl <<'NCL'
> let gens = import gens in
> {
>   ruff =
>     gens.defaults { line-length = 100, lint.outputs = ["E"] }
>     & {
>       target-version | default = "py%{ruff.inputs.python}",
>       inputs.python | default = "313",
>       outputs."ruff.toml" = ruff,
>     },
> }
> NCL
```

```scrut
$ cat > itself/gens.ncl <<'NCL'
> let tools = import tools in
> { registries.tools.path = "tools" }
> & tools.ruff
> & { ruff = { line-length = 88, inputs.python = "314" } }
> NCL
```

```scrut
$ gens -C itself sync
ruff.toml#line-length: created 88, set in gens.ncl:4
ruff.toml#lint.outputs[="E"]: created "E", tools default
ruff.toml#target-version: created "py314", set through the package, from values the project sets
```

```scrut
$ gens -C itself trace 'ruff.toml#line-length'
ruff.toml#line-length = 88
  as gens wrote it
  set in   gens.ncl:4
  default  100, tools ruff/main.ncl:4
  path     ruff.line-length, kept in sync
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
