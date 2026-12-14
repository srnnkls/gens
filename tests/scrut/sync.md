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

A second sync with `--check` finds nothing to do, and `explain` names each value's origin.

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --check
```

```scrut
$ gens -C "$project" explain 'Cargo.toml#lints.clippy.todo'
Cargo.toml#lints.clippy.todo ← rust.lints.clippy.todo @ loqui (as written)
```

```scrut
$ gens -C "$project" explain 'rustfmt.toml#max_width'
rustfmt.toml#max_width ← rust.format.max_width @ loqui (as written)
```

## The user edits a managed value

`explain` reports the edit and `sync` refuses to overwrite it.

```scrut
$ cp "$project/rustfmt.toml" rustfmt.keep
```

```scrut
$ perl -pi -e 's/^max_width = 100/max_width = 120/' "$project/rustfmt.toml"
```

```scrut
$ gens -C "$project" explain 'rustfmt.toml#max_width'
rustfmt.toml#max_width ← rust.format.max_width @ loqui (edited since written)
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
rustfmt.toml#max_width: conflict, edited since written ← rust.format.max_width @ loqui
[1]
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
$ gens -C "$project" explain 'Cargo.toml#lints.clippy.todo'
Cargo.toml#lints.clippy.todo ← rust.lints.clippy.todo @ loqui, set in gens.ncl (as written)
```

```scrut
$ gens -C "$project" explain 'Cargo.toml#lints.clippy.unwrap_used'
Cargo.toml#lints.clippy.unwrap_used ← rust.lints.clippy.unwrap_used @ loqui (as written)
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
rust-toolchain.toml#toolchain.channel: replaced ← rust.toolchain.channel @ loqui, set in gens.ncl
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
$ gens -C "$project" sync --registry loqui="$registry/loqui" | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c | sed 's/^ *//'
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
crates/beta/Cargo.toml#lints.workspace: removed ← rust.lints @ loqui
crates/beta/Cargo.toml#package.edition: removed ← rust.package.edition @ loqui
crates/beta/Cargo.toml#package.rust-version: removed ← rust.package.rust-version @ loqui
```

```scrut
$ cat "$project/crates/beta/Cargo.toml"
[package]
name = "beta"
version = "0.1.0"
```

## A member with lints of its own

Cargo refuses inherited lints beside a member's own, so the sync conflicts until the member's
lints move out; `--adopt` does not take them over.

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
crates/alpha/Cargo.toml#lints.workspace: conflict, the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect] ← rust.lints @ loqui
[1]
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --adopt
crates/alpha/Cargo.toml#lints.workspace: conflict, the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect] ← rust.lints @ loqui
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
rustfmt.toml#hard_tabs: created ← local.outputs."rustfmt.toml".hard_tabs, from no registry entry
```

```scrut
$ gens -C loose explain 'rustfmt.toml#hard_tabs'
rustfmt.toml#hard_tabs ← local.outputs."rustfmt.toml".hard_tabs, from no registry entry (as written)
```

## Files written whole

A string writes its file whole, as text: gens owns all of it, a file in any format, and reports
and retracts it like a value. `import "…" as 'Text` reads one from the registry. A record still
writes values, into a file of their own too, and a file gens created goes once nothing gens
wrote is left in it. A file marked `gens.Seed` is written once and then belongs to the project.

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
.config/mise/conf.d/loqui.toml#tools.hk: created ← common.tools.hk @ common
.config/mise/conf.d/loqui.toml#tools.pkl: created ← common.tools.pkl @ common
.loqui/hk/common.pkl: created ← common.hook @ common
NOTES.md: created ← common.outputs."NOTES.md" @ common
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
$ gens -C whole explain .loqui/hk/common.pkl
.loqui/hk/common.pkl ← common.hook @ common (as written)
```

An edited file conflicts; an edited seeded file is the project's.

```scrut
$ echo '// mine' >> whole/.loqui/hk/common.pkl
```

```scrut
$ echo 'More notes.' >> whole/NOTES.md
```

```scrut
$ gens -C whole sync
.loqui/hk/common.pkl: conflict, edited since written ← common.hook @ common
[1]
```

```scrut
$ cp common/hk.pkl whole/.loqui/hk/common.pkl
```

```scrut
$ gens -C whole sync --check
```

Dropping the package removes what it wrote and releases the seeded file.

```scrut
$ echo '{}' > whole/gens.ncl
```

```scrut
$ gens -C whole sync
.config/mise/conf.d/loqui.toml#tools.hk: removed ← common.tools.hk @ common
.config/mise/conf.d/loqui.toml#tools.pkl: removed ← common.tools.pkl @ common
.loqui/hk/common.pkl: removed ← common.hook @ common
NOTES.md: released ← common.outputs."NOTES.md" @ common
```

```scrut
$ ls -A whole
.gens
NOTES.md
gens.lock
gens.ncl
```

A file gens did not write conflicts until `--adopt` takes it over.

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
.loqui/hk/common.pkl: conflict, set outside gens; --adopt takes it over ← common.hook @ common
```

```scrut
$ gens -C whole sync --adopt | grep common.pkl
.loqui/hk/common.pkl: replaced ← common.hook @ common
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
.loqui/hk/python.pkl: created ← templated.outputs.".loqui/hk/python.pkl" @ common
```

```scrut
$ cat whole/.loqui/hk/python.pkl
amends "package://example/hk@1#/Config.pkl"
python = "3.13"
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
seed.toml#a: created ← seeded.outputs."seed.toml".a, from no registry entry
```

`gens explain` says so: the value is the project's from then on.

```scrut
$ gens -C whole explain 'seed.toml#a'
seed.toml#a ← seeded.outputs."seed.toml".a, from no registry entry (seeded, the project's since)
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

A file written whole that an output turns into values is released, and `--adopt` takes over the
values it already holds.

```scrut
$ cat > whole/gens.ncl <<'NCL'
> let gens = import gens in
> { ci = { outputs = { "ci.yml" | gens.Seed = "name: ci\non: push\n" } } }
> NCL
```

```scrut
$ gens -C whole sync | grep ci.yml
ci.yml: created ← ci.outputs."ci.yml", from no registry entry
```

```scrut
$ echo '{ ci = { outputs = { "ci.yml" = { name = "ci", permissions.contents = "read" } } } }' > whole/gens.ncl
```

```scrut
$ gens -C whole sync --adopt
ci.yml#permissions.contents: created ← ci.outputs."ci.yml".permissions.contents, from no registry entry
ci.yml: released ← ci.outputs."ci.yml", from no registry entry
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
strict.toml#name: created ← strict.data.name @ strict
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
strict.toml#name: replaced ← strict.data.name @ strict, set in gens.ncl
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
gens repository at the running gens's tag, pinned like any other.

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
      git = "*/gens-git", (glob)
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
Cargo\.toml#profile\.release\.lto: replaced ← rust\.release\.lto @ loqui [0-9a-f]{7} (regex)
```

The core library stays pinned to its tagged commit; loqui moves to its new head.

```scrut
$ grep -e "$(git -C "$GENS_CORE_GIT" rev-parse HEAD)" -e "$(git -C loqui-git rev-parse HEAD)" fetched/gens.lock
      commit = "[0-9a-f]{40}", (regex)
      commit = "[0-9a-f]{40}", (regex)
```

`explain` names the commit a value was written from, loqui's head.

```scrut
$ gens -C fetched explain 'Cargo.toml#profile.release.lto'
Cargo\.toml#profile\.release\.lto ← rust\.release\.lto @ loqui [0-9a-f]{7} \(as written\) (regex)
```

```scrut
$ gens -C fetched explain 'Cargo.toml#profile.release.lto' | grep -c "@ loqui $(git -C loqui-git rev-parse --short=7 HEAD) "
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
rustfmt.toml#max_width: created ← base.format.max_width @ extra
```

```scrut
$ cat nested/rustfmt.toml
max_width = 90
```

A registry needing a newer gens is refused, and so is one declaring gens's core library, `gens`, itself.

```scrut
$ echo '{ gens = "99.0" }' > extra/gens.ncl
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra needs gens 99.0 or newer; this is gens * (glob)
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
dist.toml#ci: created ← tool.outputs."dist.toml".ci, from no registry entry
extra.toml#on: created ← tool.outputs."extra.toml".on, from no registry entry
rustfmt.toml#max_width: created ← tool.width, from no registry entry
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
.github/workflows/ci.yml#on.pull_request: created ← ci.outputs.".github/workflows/ci.yml".on.pull_request, from no registry entry
.github/workflows/ci.yml#on.push.branches[="main"]: created ← ci.outputs.".github/workflows/ci.yml".on.push.branches, from no registry entry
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
.github/workflows/ci.yml#jobs.gate.steps: created ← ci.outputs.".github/workflows/ci.yml".jobs.gate.steps, from no registry entry
.github/workflows/ci.yml#name: created ← ci.outputs.".github/workflows/ci.yml".name, from no registry entry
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
.github/workflows/ci.yml#name: replaced ← ci.outputs.".github/workflows/ci.yml".name, from no registry entry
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
lints.toml#rust.unsafe_code: created ← lints.outputs."lints.toml".rust.unsafe_code, from no registry entry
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
loose.jsonc#name: created ← jsonc.outputs."loose.jsonc".name, from no registry entry
strict.json#name: created ← json.outputs."strict.json".name, from no registry entry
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
$ gens -C pinned sync --adopt
.github/workflows/ci.yml#jobs.gate.steps: replaced ← ci.outputs.".github/workflows/ci.yml".jobs.gate.steps, from no registry entry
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
$ gens -C reshaped sync --adopt > /dev/null && cat reshaped/mise.toml
[tools]
rust = { components = ["clippy", "rustfmt"], version = "1.100.1" }
```
