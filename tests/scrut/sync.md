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
$ load project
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
$ yq -o json -I 0 '(.lints | keys), .lints.clippy.todo' "$project/Cargo.toml"
["clippy","rust"]
"deny"
```

```scrut
$ diff "$fixtures/project/Cargo.toml" "$project/Cargo.toml" | grep '^<'
[1]
```

```scrut
$ yq .max_width "$project/rustfmt.toml"
100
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
$ load project.wide-format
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
$ cp "$project/rustfmt.toml" rustfmt.keep && load project.no-width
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
$ load added
```

```scrut
$ gens -C added sync > /dev/null && load added.by-hand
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
$ load added.one-rule && gens -C added sync --replace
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
$ load project.customized
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
Cargo.toml#lints.clippy.print_stdout: created "deny", set in gens.ncl:6
Cargo.toml#lints.clippy.todo: "deny" → "warn", set in gens.ncl:5
```

```scrut
$ yq -o json -I 0 '.lints.clippy | pick(["todo", "print_stdout"])' "$project/Cargo.toml"
{"todo":"warn","print_stdout":"deny"}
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
$ load project.newer-toolchain
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
```

```scrut
$ yq .toolchain.channel "$project/rust-toolchain.toml"
1.100.2
```

```scrut
$ mv toolchain.keep "$project/rust-toolchain.toml"
```

Set in `gens.ncl` instead, the value is kept in sync like every other override.

```scrut
$ load project.set-toolchain
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui"
rust-toolchain.toml#toolchain.channel: "1.100.1" → "1.101.0", set in gens.ncl:7
```

```scrut
$ yq .toolchain.channel "$project/rust-toolchain.toml"
1.101.0
```

## Two packages write the same value

The sync is refused, naming both packages.

```scrut
$ load extra && load project.two-writers
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" 2>&1
error: rustfmt.toml#max_width: written by rust.format.max_width and by other.width as max_width
[1]
```

## Two entries bring the same package

A package two entries share is merged once, and its values trace to the line it declares them on.

```scrut
$ load twice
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
$ load project.computed-registry
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" 2>&1
error: `registries.loqui.branch` holds literal data only
[1]
```

A directory given on the command line stands in for a registry `gens.ncl` declares, and only
for one.

```scrut
$ load project.plain
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --registry other="$registry/loqui" 2>&1
error: --registry other: gens.ncl declares no registry other
[1]
```

## The crate grows into a workspace

The table moves to `[workspace.lints]` and every crate inherits it.

```scrut
$ load project.workspace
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
$ (cd "$project" && yq -o json -I 0 '[.. | select(has("workspace")) | path | join(".")]' Cargo.toml crates/alpha/Cargo.toml crates/beta/Cargo.toml)
["","package.edition","package.rust-version","lints"]
["package.edition","package.rust-version","lints"]
["package.edition","package.rust-version","lints"]
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" --check
```

## Per-package lints

With `layouts."Cargo.toml".lints = 'package`, each member holds the table and the root keeps no
`[workspace.lints]` table, not even an empty one.

```scrut
$ load project.package-lints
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
$ (cd "$project" && yq -o json -I 0 '[.workspace.lints, (.lints | keys)]' Cargo.toml crates/alpha/Cargo.toml)
[null,["clippy","rust"]]
[null,["clippy","rust"]]
```

## A member leaves the workspace

What gens wrote into the excluded crate is removed.

```scrut
$ load project.plain
```

```scrut
$ gens -C "$project" sync --registry loqui="$registry/loqui" > /dev/null
```

```scrut
$ load project.member-excluded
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
$ load project.member-lints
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
$ load editor
```

```scrut
$ gens -C editor sync
settings.jsonc#rulers.default: conflict, the editor takes either its default rulers or yours
[1]
```

```scrut
$ load editor.no-column && gens -C editor sync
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
$ load alone
```

```scrut
$ gens -C alone sync && gens -C alone sync --check
a.toml#lints.clippy: created { all = "deny" }, from no registry entry
a.toml#lints.workspace: created true, from no registry entry
```

```scrut
$ load alone.own-lint && gens -C alone sync --check
a.toml#lints.workspace: conflict, it stands alone
[1]
```

## A project using `.rustfmt.toml` keeps that name

```scrut
$ load dotted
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
$ yq .max_width dotted/.rustfmt.toml
100
```

## A package from no registry entry

A package the project writes itself has no registry entry to compare with; its lineage says so.

```scrut
$ load loose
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
$ load quoted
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
$ load lettered && gens -C lettered sync > /dev/null && gens -C lettered trace 'a.toml#t'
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
$ load keyed
```

A project adds a table or overrides a value in one with plain fields; a table written by hand
stays the project's.

```scrut
$ load listed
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
$ load listed.other-reason && gens -C listed sync --keep
deny.toml#bans.deny[crate="openssl"].reason: kept in gens.ncl as cargo-deny.bans.deny.openssl.reason
```

```scrut
$ cat listed/gens.ncl
let keyed = import keyed in
{ registries.keyed.path = "../keyed" }
& keyed.deny
& { cargo-deny.bans.deny.redb.wrappers = ["store"] }
& {
  cargo-deny = {
    bans = {
      deny = {
        openssl = {
          reason = "rustls only",
        },
      },
    },
  },
}
```

```scrut
$ load listed.no-reason-set && gens -C listed sync
deny.toml#bans.deny[crate="openssl"].reason: "rustls only" → "use rustls", keyed default
```

```scrut
$ gens -C listed trace 'deny.toml#bans.deny[crate="openssl"]' | head -n 1
deny.toml#bans.deny[crate="openssl"]: 3 values, as gens wrote them
```

```scrut
$ load listed.no-reason && gens -C listed sync --keep
deny.toml#bans.deny[crate="openssl"].reason: conflict, deleted since gens wrote it; gens would write "use rustls", keyed default; --replace writes it again
[1]
```

A table `gens.ncl` no longer declares goes, and the one written by hand stays.

```scrut
$ load listed.no-redb && gens -C listed sync --replace
deny.toml#bans.deny[crate="openssl"].reason: created "use rustls", keyed default
deny.toml#bans.deny[crate="redb"]: removed { crate = "redb" }, set in gens.ncl
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], set in gens.ncl
```

```scrut
$ cat listed/deny.toml
[[bans.deny]]
crate = "regex" # by hand

[[bans.deny]]
crate = "openssl"
wrappers = ["native-tls"]
reason = "use rustls"
```

A field the project adds to a table gens wrote stays the project's, and the table stays with it once
no package declares it.

```scrut
$ load grown && gens -C grown sync > /dev/null
```

```scrut
$ load grown.versions && gens -C grown sync --check
```

```scrut
$ load grown.redb-only && gens -C grown sync && cat grown/deny.toml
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
$ load keyed.atty && gens -C listed sync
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
$ load listed.atty-twice && gens -C listed sync
deny.toml#bans.deny[crate="atty"]: conflict, several entries share its key
[1]
```

A list frozen whole that turns into a keyed one hands its tables over, so the ones no longer
declared go with the same sync. The same holds for any value frozen whole and then declared in
parts.

```scrut
$ load thawed
```

```scrut
$ gens -C thawed sync
Cargo.toml#bin: created [{ name = "serve", path = "serve.rs" },…, from no registry entry
Cargo.toml#features: created { default = ["tls"], extra = [] }, from no registry entry
```

```scrut
$ load thawed.in-parts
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
$ load shared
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
$ load shared.store-file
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
$ cp -R shared left && load shared.one-package && gens -C shared sync && cat shared/deny.toml
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], from no registry entry
[[bans.deny]]
crate = "redb"
# the store alone opens it
reason = "one writer" # see STORE.md
```

The table stays for the package left, and goes with the last.

```scrut
$ load left && gens -C left sync && gens -C left trace deny.toml
deny.toml#bans.deny[crate="redb"].reason: removed "one writer", from no registry entry
deny.toml: 2 values, as gens wrote them
  created by gens; it goes once nothing gens wrote is left
  bans.deny[crate="redb"]           = { crate = "redb" }  from no registry entry
  bans.deny[crate="redb"].wrappers  = ["store"]           from no registry entry
```

```scrut
$ load left.empty && gens -C left sync && ls left
deny.toml#bans.deny[crate="redb"]: removed { crate = "redb" }, from no registry entry
deny.toml#bans.deny[crate="redb"].wrappers: removed ["store"], from no registry entry
gens.ncl
store.yaml
tables.toml
```

A field has one package, and a list one field telling its tables apart.

```scrut
$ load claimed && gens -C claimed sync 2>&1
error: a.toml#list[id="x"].on: written by b.outputs."a.toml".list.x.on and by a.outputs."a.toml".list.x.on as list[id="x"].on
[1]
```

```scrut
$ load claimed.by-name && gens -C claimed sync 2>&1
error: a.toml#list[name="y"]: written by b.outputs."a.toml".list.y and by a.outputs."a.toml".list.x as list[id="x"]
[1]
```

Each table takes the comments written inside it.

```scrut
$ load noted
```

```scrut
$ gens -C noted sync > /dev/null && cat noted/deny.toml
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
$ load hooks && load linted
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
$ load linted.by-hand
```

```scrut
$ gens -C linted sync --keep && cat linted/gens.ncl
.pre-commit-config.yaml#repos[repo="https://ruff.test"].hooks[id="check"].args: kept in gens.ncl as pre-commit.repos."https://ruff.test".hooks.check.args
let hooks = import hooks in
{ registries.hooks.path = "../hooks" }
& hooks.pre-commit
& { pre-commit.repos."https://ruff.test".hooks.format.stages = ["pre-push"] }
& {
  pre-commit = {
    repos = {
      "https://ruff.test" = {
        hooks = {
          check = {
            args = [
              "--unsafe-fixes",
            ],
          },
        },
      },
    },
  },
}
```

```scrut
$ gens -C linted sync --check
```

What it added stays once the package drops the rest.

```scrut
$ load linted.no-hooks && gens -C linted sync && cat linted/.pre-commit-config.yaml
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
$ load unlike && gens -C unlike sync 2>&1
error: a.toml#list.b.of: another table of the list holds this field marked otherwise; mark it gens.Keyed with one field in every table, or in none
[1]
```

```scrut
$ load unlike.by-name && gens -C unlike sync 2>&1
error: a.toml#list.b.of: another table of the list holds this field marked otherwise; mark it gens.Keyed with one field in every table, or in none
[1]
```

```scrut
$ load unlike.deeper && gens -C unlike sync 2>&1
error: a.toml#list.b.deep.of: gens.Keyed marks no list inside a value written whole; write the list
[1]
```

What gens cannot write as such a list fails, naming the table: one whose own field contradicts its
key, a value that is no table, and a seeded one, since gens keeps every table of the list in sync.

```scrut
$ load unlisted.other-id && gens -C unlisted sync 2>&1
error: a.toml#list.a: the table is declared as "a", but its own field id holds another; leave the field out
[1]
```

```scrut
$ load unlisted.no-table && gens -C unlisted sync 2>&1
error: a.toml#list.a: gens.Keyed "id" marks a record of tables
[1]
```

```scrut
$ load unlisted.seeded-table && gens -C unlisted sync 2>&1
error: a.toml#list.a: gens.Seed marks no table of a list marked gens.Keyed, nor a value in one; gens keeps each such table in sync
[1]
```

```scrut
$ load unlisted.marked-list && gens -C unlisted sync 2>&1
error: a.toml#list: gens.Keyed "id" marks a record holding each table under its id; for a list as written, use gens.freeze
[1]
```

A list of tables without the mark is refused too, naming both ways to declare one.

```scrut
$ load unlisted && gens -C unlisted sync 2>&1
error: a.toml#list: elements of a list of tables have no identity; declare them as a record marked gens.Keyed with the field that tells them apart, or use gens.freeze
[1]
```

So is a list of lists.

```scrut
$ load unlisted.list-of-lists && gens -C unlisted sync 2>&1
error: a.toml#list: elements of a list of tables have no identity; declare them as a record marked gens.Keyed with the field that tells them apart, or use gens.freeze
[1]
```

## A value the file already holds

A value the file holds where a package declares the same one is not gens's: gens did not write
it, so it neither updates nor removes it. `--adopt` takes over every such value and writes
nothing; `--keep` and `--replace` take them over too.

```scrut
$ load agree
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
$ load again && gens -C again sync && cat again/deny.toml
deny.toml#allow[="ISC"]: created "ISC", from no registry entry
allow = ["MIT", "MIT", "ISC"]
```

The value stays adopted until gens writes it: once the package declares another, the sync replaces
it, and from then on gens wrote it.

```scrut
$ load agree.wider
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
$ mkdir linked && ln -s shared.toml linked/rustfmt.toml && load linked && gens -C linked sync && cat linked/shared.toml
rustfmt.toml#max_width: created 100, from no registry entry
max_width = 100
```

```scrut
$ load linked.empty && gens -C linked sync && ls linked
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
$ load common && load whole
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
$ load common.repository-note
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
$ load whole.edited && load common.checkout-note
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
$ load whole.empty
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
$ load outgrown && gens -C outgrown sync
gone.toml#x: created 1, from no registry entry
noted.toml#x: created 1, from no registry entry
ours.json#x: created 1, from no registry entry
ours.toml#x: created 1, from no registry entry
```

```scrut
$ load outgrown.by-hand && gens -C outgrown sync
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
$ load terms
```

```scrut
$ gens -C terms sync
LICENSE-APACHE: created, from no registry entry
LICENSE-MIT: created, from no registry entry
```

```scrut
$ load terms.other-terms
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
$ mkdir flowing && git -C flowing init -q && load flows
```

```scrut
$ load flows.workflow && load flowing
```

```scrut
$ gens -C flowing sync
ci.yml: created, flows default
```

```scrut
$ load flowing.timeout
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
$ load flows.pull-requests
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
$ load flowing.macos && load flows.windows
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
$ load flowing.macos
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
$ load flowing.committed-timeout && git -C flowing commit -qam "Time out"
```

```scrut
$ load flows.tests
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
$ load flows.rustfmt
```

```scrut
$ gens -C flowing sync
rustfmt.toml#max_width: created 100, flows default
```

```scrut
$ load flowing.narrow && load flows.checks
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
$ load flowing.no-text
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
$ load flowing.checks-timeout && load flows.verify
```

```scrut
$ gens -C flowing sync --merge
ci.yml: conflict, gens cannot merge it, since git's history lacks the text gens last wrote; gens sync names the other ways to settle it
[1]
```

A merged file no package writes any more is the project's.

```scrut
$ load flows.checks && gens -C flowing sync --merge
```

```scrut
$ load flowing.empty
```

```scrut
$ gens -C flowing sync
ci.yml: released to the project, flows default
rustfmt.toml#max_width: removed 90, set in gens.ncl
```

A file gens did not write conflicts until `--replace` writes the package's text over it.

```scrut
$ load whole.old-hook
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
$ load common.templated && load whole.templated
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
$ load common.missing-value
```

```scrut
$ gens -C whole sync 2>&1 | head -n 2
error: contract broken by the caller
       missing field `python`
```

A value the project has to set has no default, and `gens trace` says so.

```scrut
$ load owners && load paged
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
$ load paged.open-notice && gens -C paged sync
notice.txt: replaced, set in gens.ncl:4
```

A value the package computes from several the project sets has no single path to override, so an
edit to it is kept by changing those.

```scrut
$ load paged.teams-link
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
$ load paged.unfinished && gens -C paged trace 'owners.json#team' | grep 'set in'
  set in  gens.ncl
```

A record marked `gens.Seed` seeds every value in it.

```scrut
$ load whole.seeded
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
$ load whole.edited-seed
```

```scrut
$ gens -C whole sync --check
```

A file with a layout takes values, a record of values needs a format gens edits, and a file written
whole has one writer.

```scrut
$ load whole.text-for-values
```

```scrut
$ gens -C whole sync 2>&1
error: text: rustfmt.toml has a layout, which places values into it; its output is a record
[1]
```

```scrut
$ load whole.values-for-text
```

```scrut
$ gens -C whole sync 2>&1
error: notes.txt: gens writes values into TOML, JSON and YAML; any other file is written whole, as text
[1]
```

```scrut
$ load whole.two-writers
```

```scrut
$ gens -C whole sync 2>&1
error: notes.txt: written by two.outputs."notes.txt" and by one.outputs."notes.txt"; a file written whole has one writer
[1]
```

A file written whole that an output turns into values is released, and `--replace` takes over the
values it already holds.

```scrut
$ load whole.seeded-workflow
```

```scrut
$ gens -C whole sync | grep ci.yml
ci.yml: created, from no registry entry
```

```scrut
$ load whole.workflow-values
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
$ load whole.enum-variant
```

```scrut
$ gens -C whole sync 2>&1
error: ci.toml#license.terms: 'Mit has no form in a data file; match it to plain data
[1]
```

```scrut
$ load whole.enum-tags
```

```scrut
$ gens -C whole sync 2>&1
error: ci.toml#licenses: 'Mit has no form in a data file; match it to plain data
[1]
```

A file written whole marked `gens.Executable` on its key in `outputs` carries the execute bits.
gens sets them again while the file is its own.

```scrut
$ load whole.executable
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
$ load whole.executable-values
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
$ load strict && load own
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
$ load strict.constant
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.outputs."strict.toml".size is a constant; declare it as a package field `| default` and route it
[1]
```

An output written under its path, `outputs."strict.toml" = …`, is held to the same.

```scrut
$ load strict.constant-by-path
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.outputs."tier.toml".tier is a constant; declare it as a package field `| default` and route it
[1]
```

Its values trace to the package fields they route, which `--keep` writes back to.

```scrut
$ mkdir routed && cp own/gens.ncl routed/ && load strict.routed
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
$ load routed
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
$ load strict.defaults
```

```scrut
$ gens -C own sync
strict.toml#name: created "x", strict default
```

```scrut
$ load own.own-name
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
$ load strict.seed-in-defaults
```

```scrut
$ gens -C own sync 2>&1
error: registry strict: strict.ncl: `gens.defaults` would drop the annotations on data.name; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ load strict.seeded
```

```scrut
$ gens -C own sync --check
```

## A write that fails

A sync stops at the first file it cannot write, names it, and records what it wrote before, so
the next sync goes on from there. In `stopped`, `out` is a link to nowhere: gens can make no
directory of it.

```scrut
$ mkdir stopped && ln -s nowhere stopped/out
```

```scrut
$ load kit && load stopped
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
$ load kit.size-2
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
$ ln -s nowhere stopped/in && load kit.four-files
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
$ load kit.long-name
```

```scrut
$ gens -C stopped sync 2>&1
error: n0{244}\.toml: File name too long \(os error \d+\) (regex)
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
$ load kit.no-long-name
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
$ mkdir keeping && load suite
```

```scrut
$ gens -C keeping init suite --path ../suite | tail -n 1
a.toml#x: created 1, suite default
```

```scrut
$ load keeping && load adopting
```

```scrut
$ ln -s nowhere keeping/in && ln -s nowhere adopting/in && load suite.two-files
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
$ mkdir bare && ln -s nowhere bare/in && load memo
```

```scrut
$ load memo.package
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
$ mkdir -p unreadable/a.toml && load unreadable && gens -C unreadable sync --adopt 2>&1
error: cannot read */unreadable/a.toml (glob)
[1]
```

## A value that cannot be kept beside others that can

`--keep` records each value it sets in `gens.ncl`, also when another conflicts that no override
reaches. It writes no file then: `z.toml` waits for the sync that settles them all.

```scrut
$ mkdir partial && load studio
```

```scrut
$ gens -C partial init studio --path ../studio | grep -c ': created'
5
```

```scrut
$ load partial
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
$ load partial.changed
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

The projects name their registries at `https://git.test/`, which git reads from the repositories
beside them. Commits take one date, so each has the same id in every run.

```scrut
$ git config --global url."$PWD/".insteadOf https://git.test/ && export GIT_AUTHOR_DATE=2026-01-01T00:00:00Z GIT_COMMITTER_DATE=2026-01-01T00:00:00Z
```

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
$ load fetched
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
      git = "https://git.test/loqui-git",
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
$ cp fetched/gens.lock current.lock && mv fetched/gens.lock fetched/before.ncl && load fetched.core-pinned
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
$ load fetched.any-gens && gens -C fetched sync && cmp fetched/gens.lock current.lock
```

A project allowing only a newer gens is refused, writing nothing, and names the gens to install.

```scrut
$ cp fetched/Cargo.toml Cargo.toml.keep && load fetched.newer-gens && gens -C fetched sync 2>&1
error: this project needs gens >= 99.0.1, and this is gens *; install it, e.g. mise use -g github:srnnkls/gens@99.0.1 (glob)
[1]
```

```scrut
$ cmp fetched/gens.lock current.lock && cmp fetched/Cargo.toml Cargo.toml.keep
```

```scrut
$ load fetched.no-gens && gens -C fetched sync
```

A sync keeps the pin when the registry moves on; `update` moves it, and the next sync writes
what changed.

```scrut
$ load loqui-git.wider && git -C loqui-git commit -qam wider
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
rustfmt.toml#max_width: 100 → 110, loqui default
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
$ gens -C fetched trace 'rustfmt.toml#max_width'
rustfmt.toml#max_width = 110
  as gens wrote it
  default  110, loqui [0-9a-f]{7} packages/rust/rustfmt\.toml:2 (regex)
  path     rust.format.max_width, kept in sync
```

```scrut
$ gens -C fetched trace 'rustfmt.toml#max_width' | grep -c "loqui $(git -C loqui-git rev-parse --short=7 HEAD) "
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
$ cp fetched/gens.lock gens.lock.keep && load fetched.short-pin && cp fetched/gens.lock damaged.lock
```

```scrut
$ gens -C fetched sync 2>&1
error: gens.lock: registry loqui: `1a77c26` is not a commit id, 40 or 64 hex digits; delete its entry there, and a sync pins it anew
[1]
```

```scrut
$ cmp fetched/gens.lock damaged.lock
```

```scrut
$ load fetched.no-pin && gens -C fetched sync && cmp fetched/gens.lock gens.lock.keep
```

## A version range

`version` takes the newest tag in a range of versions, `X.Y.Z` or `vX.Y.Z`, read as Cargo reads
one. The `screws` registry tags its releases:

```scrut
$ load screws
```

```scrut
$ release() { git -C screws commit -qam "$1" && git -C screws tag "$1"; }
```

```scrut
$ git -C screws init -q -b main && git -C screws add . && release v0.1.0 && git -C screws tag v0.9 && git -C screws tag nightly
```

```scrut
$ load fixed
```

```scrut
$ gens -C fixed sync
screws.toml#size: created 1, screws default
```

The lock records the range, the tag it picked and the tag's commit.

```scrut
$ cat fixed/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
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
$ load screws.size-10 && release v0.1.10 && load screws.size-9 && release v0.1.9 && load screws.size-20 && release v0.2.0 && load screws.size-11 && release v0.1.11-rc.1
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
$ load fixed.wide-range && gens -C fixed sync --check && gens -C fixed sync && cat fixed/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    screws = {
      git = "https://git.test/screws",
      version = ">=0.1, <0.3",
      tag = "v0.1.10",
      commit = "00217142e7c888f39918483030def8504a0f08de",
    },
  },
}
```

One that does not is resolved again, which a check never does.

```scrut
$ load fixed.next-minor && gens -C fixed sync --check 2>&1
error: registry screws is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ gens -C fixed sync && cat fixed/gens.lock
screws.toml#size: 10 → 20, screws default
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    screws = {
      git = "https://git.test/screws",
      version = "0.2",
      tag = "v0.2.0",
      commit = "c26126426c18cbeeadfb5391b95c388ad0db3631",
    },
  },
}
```

A range no tag matches leaves the lock alone and names the newest version there is.

```scrut
$ cp fixed/gens.lock second.lock && cp fixed/gens.ncl fixed.keep && load fixed.unreleased && gens -C fixed sync 2>&1
error: registry screws: source screws: no version tag matches `0.3`; the newest is v0.2.0
[1]
```

```scrut
$ cmp fixed/gens.lock second.lock
```

A tag and a range are two revisions, even where the range picks that tag.

```scrut
$ load fixed.tag && gens -C fixed sync --check 2>&1
error: registry screws is not pinned in gens.lock; a sync pins it
[1]
```

```scrut
$ gens -C fixed sync && cat fixed/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    screws = {
      git = "https://git.test/screws",
      tag = "v0.2.0",
      commit = "c26126426c18cbeeadfb5391b95c388ad0db3631",
    },
  },
}
```

An update names a newer version beside a tag too, and none beside a branch or a tag that names no
version.

```scrut
$ for revision in first-tag nightly main newest-tag; do load "old.$revision" && gens -C old sync >/dev/null && gens -C old update; done
screws: [0-9a-f]{7} is current; v0\.2\.0 is available (regex)
screws: [0-9a-f]{7} is current (regex)
screws: [0-9a-f]{7} is current (regex)
screws: [0-9a-f]{7} is current (regex)
```

A `rev` is a commit's full id, here that of v0.1.0.

```scrut
$ load fixed.branch-as-rev && gens -C fixed sync 2>&1
error: registry screws: `main` is not a commit id, 40 or 64 hex digits
[1]
```

```scrut
$ load fixed.rev && gens -C fixed sync && cat fixed/gens.lock
screws.toml#size: 20 → 1, screws default
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    screws = {
      git = "https://git.test/screws",
      rev = "8672ce219b99aa6dcb67e79d7b95bc68de47f965",
      commit = "8672ce219b99aa6dcb67e79d7b95bc68de47f965",
    },
  },
}
```

A registry is declared at one revision, and a range is written as in Cargo.

```scrut
$ load fixed.tag-and-version && gens -C fixed sync 2>&1
error: registry screws: set one of `branch`, `tag`, `rev` and `version`
[1]
```

```scrut
$ load fixed.no-comma && gens -C fixed sync 2>&1
error: registry screws: `0.1 <0.3` is not a version range, as in "0.3" or ">=0.2, <0.4": expected comma after minor version number, found '<'
[1]
```

```scrut
$ mv fixed.keep fixed/gens.ncl && gens -C fixed sync && cmp fixed/gens.lock second.lock
screws.toml#size: 1 → 20, screws default
```

A registry's manifest takes a range for a registry it imports, and the project's lock pins its tag
too.

```scrut
$ load drill && load box
```

```scrut
$ gens -C box sync && cat box/gens.lock
drill.toml#size: created 10, drill default
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    "drill/screws" = {
      git = "*/screws", (glob)
      version = "0.1",
      tag = "v0.1.10",
      commit = "00217142e7c888f39918483030def8504a0f08de",
    },
  },
}
```

Only the registry declaring it can take a newer version, so an update of the project names none.

```scrut
$ gens -C box update
drill/screws: [0-9a-f]{7} \(v0\.1\.10\) is current (regex)
```

Registries importing one source in different ranges share the newest version in all of them, here
v0.1.10 though `axe` alone would take v0.2.0.

```scrut
$ load axe && load bench
```

```scrut
$ gens -C bench sync && cat bench/gens.lock
axe.toml#size: created 10, axe default
drill.toml#size: created 10, drill default
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    "axe/screws" = {
      git = "https://git.test/screws",
      version = ">=0.1, <0.3",
      tag = "v0.1.10",
      commit = "00217142e7c888f39918483030def8504a0f08de",
    },
  },
}
```

```scrut
$ cp bench/gens.lock bench.lock && gens -C bench sync --check && gens -C bench update && cmp bench/gens.lock bench.lock
axe/screws: [0-9a-f]{7} \(v0\.1\.10\) is current (regex)
```

Ranges that share no version conflict, until `gens.ncl` declares the source.

```scrut
$ load axe.next-minor && gens -C bench sync 2>&1
error: registries axe/screws (version 0.2) and drill/screws (version 0.1) import one source, and none of its versions fits them all
[1]
```

```scrut
$ cmp bench/gens.lock bench.lock && load bench.own-screws && gens -C bench sync
axe.toml#size: 10 → 20, axe default
drill.toml#size: 10 → 20, drill default
```

## A registry's own registries

A registry's manifest, its `gens.ncl`, declares the registries it imports under names of its
own, in every file of the registry, and the oldest gens it works with. A `path` there is relative
to the registry.

```scrut
$ load extra.own-registry && load nested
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
$ load needy
```

```scrut
$ gens -C needy/project sync
ci.toml#gens: created "0.1", needy default
ci.toml#needs: created "0.1", needy default
```

```scrut
$ load needy.newer-gens && gens -C needy/project sync
ci.toml#gens: "0.1" → "0.2", needy default
ci.toml#needs: "0.1" → "0.2", needy default
```

A registry needing a newer gens is refused, and so is one declaring gens's core library, `gens`, itself.

```scrut
$ load extra.newest-gens
```

```scrut
$ gens -C nested sync 2>&1
error: registry extra needs gens >= 99.0, and this is gens *; install it, e.g. mise use -g github:srnnkls/gens@99.0 (glob)
[1]
```

```scrut
$ load extra.declares-gens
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
$ load threads
```

```scrut
$ git -C threads init -q -b main && git -C threads add . && git -C threads commit -qm threads && git -C threads tag v1
```

```scrut
$ load bolts
```

```scrut
$ git -C bolts init -q -b main && git -C bolts add . && git -C bolts commit -qm bolts
```

```scrut
$ load shelf
```

```scrut
$ gens -C shelf sync
bolts.toml#size: created 4, bolts default
```

The lock pins it under the path of names leading to it.

```scrut
$ cat shelf/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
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
$ load threads.size-5 && git -C threads commit -qam wider && gens -C shelf sync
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
$ load nuts && load rack
```

```scrut
$ gens -C rack sync 2>&1
error: registries bolts/threads and nuts/threads are one source at different revisions, the default branch and tag v1
[1]
```

A registry `gens.ncl` declares serves every registry importing its source.

```scrut
$ load rack.own-threads && gens -C rack sync
bolts.toml#size: created 4, bolts default
nuts.toml#size: created 4, nuts default
```

```scrut
$ cat rack/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    bolts = {
      git = "https://git.test/bolts",
      commit = "419b5d8f47cdc6843690e698ceb39d91aaba6edc",
    },
    threads = {
      git = "https://git.test/threads",
      tag = "v1",
      commit = "4d3c62469c0792c62568742704ce8fa3ba4ae2d9",
    },
  },
}
```

Two registries may import each other.

```scrut
$ load threads.imports-bolts && git -C threads add gens.ncl && git -C threads commit -qm bolts
```

```scrut
$ gens -C shelf update && gens -C shelf sync
bolts: [0-9a-f]{7} is current (regex)
bolts/threads: [0-9a-f]{7} → [0-9a-f]{7} (regex)
```

A `path` in a git registry stays inside its repository.

```scrut
$ load threads.outside && git -C threads commit -qam nuts && gens -C shelf update 2>&1
error: registry bolts/threads/nuts: `path` leaves the repository; a `git` registry names another
[1]
```

One directory of a repository is one registry, however its path is written and however deep the
registries importing it lie.

```scrut
$ load bins && git -C bins init -q -b main && git -C bins add . && git -C bins commit -qm bins
```

```scrut
$ load trays
```

```scrut
$ gens -C trays sync && gens -C trays sync --check
low.toml#size: created 4, low default
mid.toml#size: created 4, mid default
top.toml#size: created 4, top default
```

So two revisions of it conflict, whatever the spelling.

```scrut
$ load trays.tagged && gens -C trays sync 2>&1
error: registries low/base and top/base/bins are one source at different revisions, the default branch and tag v1
[1]
```

A pin holds for every spelling, and the lock keeps the one it was written with.

```scrut
$ load tray && gens -C tray sync && cp tray/gens.lock tray/first.lock && cat tray/gens.lock
# Written by gens: the commit each git registry is pinned to. `gens update` moves pins.
{
  registries = {
    bins = {
      git = "https://git.test/bins",
      dir = "in//two",
      commit = "badcd4fd9b37f6a2a2d056c3081fb6c2950118b9",
    },
  },
}
```

```scrut
$ load bins.size-5 && git -C bins commit -qam wider && gens -C tray sync --check && gens -C tray sync && cmp tray/gens.lock tray/first.lock
```

```scrut
$ load tray.one-slash && gens -C tray sync --check && cmp tray/gens.lock tray/first.lock
```

## Outputs beyond a literal record

gens reads which value an output writes from the record literal defining `outputs`. A file another
expression adds, an `if` beside the literal or a second definition of `outputs`, is written whole
from the package's `outputs`, and the literal's values keep their references.

```scrut
$ load beyond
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
$ load itself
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
$ load nulls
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
$ load commented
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
$ load commented.own-name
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
$ load commented.toml-lints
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
$ load commented.json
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
$ load pinned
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
$ load reshaped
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
