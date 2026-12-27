---
shell: tests/scrut/fixture
---

# .gens/state.ncl

gens keeps what it wrote last in `.gens/state.ncl`: under `entries` each value by its hash, under
`origins` where it came from. It also reads what an older gens left there, or a hand.

```scrut
$ mkdir kit base && cat > kit/main.ncl <<'NCL'
> let gens = import gens in
> { kit = { kit = {
>   a | default = 1,
>   c | default = 3,
>   names | default = ["x"],
>   level | default = "warn",
>   outputs."m.toml" = {
>     a = kit.a,
>     t = { c = kit.c },
>     names = kit.names,
>     rules | gens.Keyed "id" = { one = { level = kit.level } },
>   },
> } } }
> NCL
```

```scrut
$ cat > base/gens.ncl <<'NCL'
> let kit = import kit in
> { registries.kit.path = "../kit" }
> & kit.kit
> NCL
```

```scrut
$ gens -C base sync && cat base/.gens/state.ncl
m.toml#a: created 1, kit default
m.toml#names[="x"]: created "x", kit default
m.toml#rules[id="one"]: created { id = "one" }, kit default
m.toml#rules[id="one"].level: created "warn", kit default
m.toml#t.c: created 3, kit default
# Written by gens sync: what it wrote into each file, and where each value came from.
{
  "m.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        a = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
        "names[=\"x\"]" = { owned = "ba2df4903a2c14e86dc3bcca58911b44ac1d2514b7227bf6eb08cfb978f55a1b" },
        "rules[id=\"one\"]" = { owned = "a053645aeca08b45534651dc61cac87ba29cc8ecde8736a51d60cb607010602e" },
        "rules[id=\"one\"].level" = { owned = "044ac6d152a5f0dfe71dc47ff67627c16a1a8b97cac0b441c6c2eec6682246d0" },
        "t.c" = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
      },
      containers = [
        "names",
        "rules",
        "rules[id=\"one\"]",
        "t",
      ],
    },
    origins = {
      a = "kit/kit.a",
      "names[=\"x\"]" = "kit/kit.names",
      "rules[id=\"one\"]" = "kit/kit.outputs.\"m.toml\".rules.one",
      "rules[id=\"one\"].level" = "kit/kit.outputs.\"m.toml\".rules.one.level",
      "t.c" = "kit/kit.c",
    },
    registries = {
      kit = {
        registry = "kit",
      },
    },
    created = true,
  },
}
```

A first sync leaves the file though it writes nothing else; an editor knows the project by it:

```scrut
$ mkdir nothing && echo '{}' > nothing/gens.ncl && gens -C nothing sync && cat nothing/.gens/state.ncl
# Written by gens sync: what it wrote into each file, and where each value came from.
{}
```

Each state below is that one with an edit, written in Nickel over the data gens left. `amend` edits a
project's, `edited` a copy of the base's, and `check` asks what a sync would do.

```scrut
$ cat > edit.ncl <<'NCL'
> let rec edit = fun path change data =>
>   if path == [] then change data
>   else
>     let field = std.array.first path in
>     let inner = edit (std.array.drop_first path) change (std.record.get field data) in
>     std.record.update field inner data
> in
> {
>   at = edit,
>   values = edit ["m.toml"],
>   entries = edit ["m.toml", "record", "entries"],
>   origins = edit ["m.toml", "origins"],
> }
> NCL
```

```scrut
$ amend() { mv "$1/.gens/state.ncl" "$1/.gens/before.ncl" && printf 'let { at, values, entries, origins } = import "%s/edit.ncl" in\n(import "before.ncl") |> %s\n' "$PWD" "$2" > "$1/.gens/state.ncl"; }
```

```scrut
$ edited() { at="edited.$((++edits))"; cp -R base "$at" && amend "$at" "$1"; }
```

```scrut
$ check() { for edit; do edited "$edit"; gens -C "$at" sync --check 2>&1 && echo aligned; done; }
```

## A value without an origin

It is gens's all the same:

```scrut
$ check 'origins (fun _ => {})' 'origins (std.record.remove "a")' 'origins (std.record.remove "names[=\"x\"]")'
aligned
aligned
aligned
```

```scrut
$ edited 'origins (std.record.remove "a")'; gens -C "$at" trace 'm.toml#a'; perl -pi -e 's/a = kit.a,//' kit/main.ncl; cp -R "$at" dropped && gens -C dropped trace 'm.toml#a'; gens -C dropped sync
m.toml#a = 1
  as gens wrote it
  default  1, kit main.ncl:3
  path     kit.a, kept in sync
m.toml#a = 1
  as gens wrote it; no package writes it any more, so gens removes it
m.toml#a: removed 1
```

```scrut
$ perl -pi -e 's/^(.*"m.toml" = \{)/$1 a = kit.a,/' kit/main.ncl; gens -C "$at" sync && cmp base/.gens/state.ncl "$at/.gens/state.ncl"
```

## An origin without a value

gens wrote nothing there, so it says nothing of it:

```scrut
$ check 'origins (std.record.insert "zz" "kit/kit.zz")' 'origins (std.record.insert "a.b" "kit/kit.a.b")' 'origins (std.record.insert "t.\"c\"" "kit/kit.other")'
aligned
aligned
aligned
```

Where a value has none of its own, the origin of the table around it is the next best:

```scrut
$ edited 'origins (std.record.remove "t.c") |> origins (std.record.insert "t" "kit/kit.t")'; sed 's|t = { c = kit.c },||' kit/main.ncl > fewer.ncl; mkdir fewer && mv fewer.ncl fewer/main.ncl; perl -pi -e 's|\.\./kit|../fewer|' "$at/gens.ncl"; gens -C "$at" trace 'm.toml#t.c'
m.toml#t.c = 3
  as gens wrote it; no package writes it any more, so gens removes it
  path  kit.t, kept in sync
```

A value whose entry is gone is the project's:

```scrut
$ edited 'entries (std.record.remove "a")'; gens -C "$at" trace 'm.toml#a'; gens -C "$at" sync; grep -c 'a = { owned' "$at/.gens/state.ncl"
m.toml#a = 1
  holds what gens writes, but gens did not write it
  default  1, kit main.ncl:3
  path     kit.a, kept in sync
  to have gens keep it in sync, run gens sync --adopt
0
[1]
```

```scrut
$ for edit in 'entries (fun _ => {})' "at [\"m.toml\", \"record\", \"scheme\"] (fun _ => 'meros-9)"; do edited "$edit"; gens -C "$at" trace m.toml; gens -C "$at" sync; tail -n 1 "$at/.gens/state.ncl"; done
m.toml: 5 values
  created by gens; it goes once nothing gens wrote is left
  a                      = 1               default, kit main.ncl:3; holds what gens writes, but gens did not write it
  names                  "x"               default, kit main.ncl:5; holds what gens writes, but gens did not write it
  rules[id="one"]        = { id = "one" }  default, kit main.ncl:6; holds what gens writes, but gens did not write it
  rules[id="one"].level  = "warn"          default, kit main.ncl:6; holds what gens writes, but gens did not write it
  t.c                    = 3               default, kit main.ncl:4; holds what gens writes, but gens did not write it
  a = 1: to have gens keep it in sync, run gens sync --adopt
  names "x": to have gens keep it in sync, run gens sync --adopt
  rules[id="one"] = { id = "one" }: to have gens keep it in sync, run gens sync --adopt
  rules[id="one"].level = "warn": to have gens keep it in sync, run gens sync --adopt
  t.c = 3: to have gens keep it in sync, run gens sync --adopt
{}
m.toml: 5 values
  created by gens; it goes once nothing gens wrote is left
  a                      = 1               default, kit main.ncl:3; holds what gens writes, but gens did not write it
  names                  "x"               default, kit main.ncl:5; holds what gens writes, but gens did not write it
  rules[id="one"]        = { id = "one" }  default, kit main.ncl:6; holds what gens writes, but gens did not write it
  rules[id="one"].level  = "warn"          default, kit main.ncl:6; holds what gens writes, but gens did not write it
  t.c                    = 3               default, kit main.ncl:4; holds what gens writes, but gens did not write it
  a = 1: to have gens keep it in sync, run gens sync --adopt
  names "x": to have gens keep it in sync, run gens sync --adopt
  rules[id="one"] = { id = "one" }: to have gens keep it in sync, run gens sync --adopt
  rules[id="one"].level = "warn": to have gens keep it in sync, run gens sync --adopt
  t.c = 3: to have gens keep it in sync, run gens sync --adopt
{}
```

A package can write such a file whole, which it cannot while values are recorded in it:

```scrut
$ for project in kept emptied; do cp -R base "$project" && echo '{ own.outputs."m.toml" = "a = 2\n" }' > "$project/gens.ncl"; done; amend emptied 'entries (fun _ => {})'; for project in kept emptied; do gens -C "$project" sync --replace 2>&1; done; cat emptied/m.toml
error: m.toml: switches from values to a whole file; sync once without it first
m.toml: replaced, from no registry entry
a = 2
```

A comment gens wrote beside such a value is still gens's to replace:

```scrut
$ mkdir commented && printf '# the name\nname: ci\n' > commented/data.yml && echo '{ ci.outputs."ci.yml".name = (import "data.yml").name }' > commented/gens.ncl && gens -C commented sync && cat commented/ci.yml
ci.yml#name: created "ci", from no registry entry
# the name
name: ci
```

```scrut
$ amend commented 'at ["ci.yml", "record", "entries"] (fun _ => {})' && printf '# its name\nname: cd\n' > commented/data.yml && gens -C commented sync --replace && cat commented/ci.yml
ci.yml#name: "ci" → "cd", from no registry entry
# its name
name: cd
```

## A comment inside a value

Its place in the value is recorded with it, so gens takes its own away again and leaves the
project's:

```scrut
$ mkdir listed && printf 'steps:\n  - run: one\n  # by hand\n  - run: two\n' > listed/data.yml && echo 'let gens = import gens in { ci.outputs."ci.yml".steps = gens.freeze (import "data.yml").steps }' > listed/gens.ncl && gens -C listed sync && sed -n '/comments = /,/^      }/p' listed/.gens/state.ncl
ci.yml#steps: created [{"run": "one"}, {"run": "two"}], from no registry entry
      comments = {
        steps = [
          {
            within = [
              1,
            ],
            slot = "above",
            text = "by hand",
          },
        ],
      },
```

```scrut
$ perl -pi -e 's/^( *)- run: one/$1# mine\n$&/' listed/ci.yml && perl -ni -e 'print unless /by hand/' listed/data.yml && gens -C listed sync; cat listed/ci.yml
steps:
  # mine
  - run: one
  - run: two
```

## Flags

`adopted` and `sources` tell more of a value with an origin, and nothing of any other:

```scrut
$ for flags in 'adopted = ["a"]' 'adopted = ["zz", "a..b"]' "sources = { a = 'project }" "sources = { zz = 'project }"; do edited "values (fun written => written & { $flags })"; gens -C "$at" trace 'm.toml#a' | sed -n 2p; done
  adopted by gens as the file held it
  as gens wrote it
  as gens wrote it
  as gens wrote it
```

```scrut
$ edited 'values (std.record.insert "adopted" ["a"]) |> origins (std.record.remove "a")'; gens -C "$at" trace 'm.toml#a' | sed -n 2p
  as gens wrote it
```

A value gens adopted is no longer one once a package only seeds it:

```scrut
$ mkdir seeded && echo 'a = 1' > seeded/s.toml && echo '{ own.outputs."s.toml".a = 1 }' > seeded/gens.ncl && gens -C seeded sync --adopt && sed -n '/adopted/,/]/p' seeded/.gens/state.ncl
    adopted = [
      "a",
    ],
```

```scrut
$ echo 'let gens = import gens in { own.outputs."s.toml" = { a | gens.Seed = 1 } }' > seeded/gens.ncl && gens -C seeded sync && grep -E 'a = |adopted' seeded/.gens/state.ncl
        a = { seeded = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
      a = "own/own.outputs.\"s.toml\".a",
      a = 'unregistered,
```

## A table that becomes a value

What `--keep` records of a table that is one value now takes the place of the values recorded
inside it, and of their comments, also while another conflict waits:

```scrut
$ mkdir table became && printf '# the first\nc: 1\nd: 2\n' > table/t.yml && cat > table/main.ncl <<'NCL'
> let gens = import gens in
> { table = { table = {
>   t = gens.defaults (import "t.yml"),
>   x | default = "u",
>   outputs."m.yml" = { t = table.t },
>   outputs."n.yml" = { x = std.string.uppercase table.x },
> } } }
> NCL
```

```scrut
$ printf 'let table = import table in\n{ registries.table.path = "../table" } & table.table\n' > became/gens.ncl && gens -C became sync > /dev/null && sed -n '/"m.yml"/,/^    }/p' became/.gens/state.ncl
  "m.yml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "t.c" = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
        "t.d" = { owned = "d4735e3a265e16eee03f59718b9b5d03019c07d8b6c51f90da3a666eec13ab35" },
      },
      containers = [
        "t",
      ],
      comments = {
        "t.c" = [
          {
            within = [],
            slot = "above",
            text = "the first",
          },
        ],
      },
    },
```

```scrut
$ perl -pi -e 's/t = gens.*/t | default = 1,/' table/main.ncl && echo 't: 3' > became/m.yml && echo 'x: mine' > became/n.yml && gens -C became sync --keep
m.yml#t: kept in gens.ncl as table.t
n.yml#x: conflict, edited to "mine" since gens wrote it; gens would write "U", table default; set table.x to keep it, --replace replaces it
[1]
```

```scrut
$ sed -n '/"m.yml"/,/^    }/p' became/.gens/state.ncl
  "m.yml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        t = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
      },
      containers = [
        "t",
      ],
    },
```

A value the file held before gens as the package declares it is recorded with its comment, also
while a conflict waits elsewhere:

```scrut
$ mkdir pinned && printf 'c: 1 # the first\nd: 2\n' > table/t.yml && perl -pi -e 's/t \| default = 1,/t = gens.defaults (import "t.yml"),/' table/main.ncl
```

```scrut
$ printf 'let table = import table in\n{ registries.table.path = "../table" } & table.table\n' > pinned/gens.ncl && printf 't:\n  c: 1 # the first\n  d: 3\n' > pinned/m.yml && echo 'x: mine' > pinned/n.yml && gens -C pinned sync --keep
m.yml#t.d: kept in gens.ncl as table.t.d
n.yml#x: conflict, "mine" set outside gens; gens would write "U", table default; set table.x to keep it, --replace replaces it
[1]
```

```scrut
$ sed -n '/"m.yml"/,/^    }/p' pinned/.gens/state.ncl
  "m.yml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        "t.c" = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
        "t.d" = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
      },
      comments = {
        "t.c" = [
          {
            within = [],
            slot = "trailing",
            text = "the first",
          },
        ],
      },
    },
```

## What an older gens or a hand left

Up to 0.4.4 gens recorded the tables and lists its values lay in as well. gens reads past them, past
an origin without a value, and past a value at an address inside a field of a keyed list's table,
where it writes none:

```scrut
$ containers="values (std.record.insert \"containers\" { names = 'Set, rules = { Keyed = \"id\" }, t = 'Members })" origin='origins (std.record.insert "zz" "kit/kit.zz")' inside='entries (std.record.insert "rules[id=\"one\"].level.max" { owned = "65be9cdcd5b786426b266b180d17be57f37d4afc0855d5b4978d8e78d11f80a6" })'
```

```scrut
$ check "$containers" "$origin" "$inside"
aligned
aligned
aligned
```

They stay in the file while there is nothing to record, and go with the next change:

```scrut
$ edited "$containers |> $origin |> $inside"; cp "$at/.gens/state.ncl" kept.ncl; gens -C "$at" sync && cmp kept.ncl "$at/.gens/state.ncl"
```

```scrut
$ for project in base "$at"; do cp -R "$project" "changed.$project" && perl -pi -e 's/& kit.kit/& { kit.a = 2 } $&/' "changed.$project/gens.ncl" && gens -C "changed.$project" sync; done; cmp changed.base/.gens/state.ncl "changed.$at/.gens/state.ncl"
m.toml#a: 1 → 2, set in gens.ncl:3
m.toml#a: 1 → 2, set in gens.ncl:3
```

Up to 0.4.7 it recorded a table of a keyed list as one value:

```scrut
$ cp -R base whole && cat > whole/.gens/state.ncl <<'NCL'
> # Written by gens sync: what it wrote into each file, and where each value came from.
> {
>   "m.toml" = {
>     record = {
>       scheme = 'meros-1,
>       entries = {
>         a = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
>         "names[=\"x\"]" = { owned = "ba2df4903a2c14e86dc3bcca58911b44ac1d2514b7227bf6eb08cfb978f55a1b" },
>         "rules[id=\"one\"]" = { owned = "65be9cdcd5b786426b266b180d17be57f37d4afc0855d5b4978d8e78d11f80a6" },
>         "t.c" = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
>       },
>       containers = [
>         "names",
>         "rules",
>         "t",
>       ],
>     },
>     origins = {
>       a = "kit/kit.a",
>       "names[=\"x\"]" = "kit/kit.names",
>       "rules[id=\"one\"]" = "kit/kit.outputs.\"m.toml\".rules.one",
>       "t.c" = "kit/kit.c",
>     },
>     registries = {
>       kit = {
>         registry = "kit",
>       },
>     },
>     created = true,
>   },
> }
> NCL
```

A trace reads its fields as the next sync records them, those that still hold what gens wrote:

```scrut
$ gens -C whole trace m.toml
m.toml: 5 values, as gens wrote them
  created by gens; it goes once nothing gens wrote is left
  a                      = 1               default, kit main.ncl:3
  names                  "x"               default, kit main.ncl:5
  rules[id="one"]        = { id = "one" }  default, kit main.ncl:6
  rules[id="one"].level  = "warn"          default, kit main.ncl:6
  t.c                    = 3               default, kit main.ncl:4
```

```scrut
$ cp -R whole synced && gens -C synced sync && cmp base/.gens/state.ncl synced/.gens/state.ncl
```

```scrut
$ cp -R whole grown && perl -pi -e 's/^id = "one"/$&\nnote = "mine"/' grown/m.toml && gens -C grown sync && cmp base/.gens/state.ncl grown/.gens/state.ncl
```

An edited one conflicts as edited:

```scrut
$ cp -R whole denied && perl -pi -e 's/"warn"/"deny"/' denied/m.toml && gens -C denied sync
m.toml#rules[id="one"].level: conflict, edited to "deny" since gens wrote it; gens would write "warn", kit default; --replace replaces it
[1]
```

A table it adopted stays adopted, field by field:

```scrut
$ cp -R whole taken && amend taken 'values (std.record.insert "adopted" ["rules[id=\"one\"]"])' && gens -C taken trace 'm.toml#rules[id="one"].level' | sed -n 2p
  adopted by gens as the file held it
```

## What is refused

A value has one spelling, and an origin a package:

```scrut
$ check 'entries (fun entries => std.record.insert "t.\"c\"" entries."t.c" entries)' 'entries (std.record.insert "a..b" { owned = "00" })' 'origins (std.record.insert "a..b" "kit/kit.a")' 'origins (std.record.insert "zz" "kit")' 'entries (std.record.update "a" { owned = "zz" })' 2>&1 | sed "s|$(pwd -P)/||"
error: edited.21/.gens/state.ncl: Deser(Other("`t.\"c\"` is not a canonical unit key"))
error: edited.22/.gens/state.ncl: Deser(Other("`a..b` is not a canonical unit key"))
error: .gens/state.ncl: m.toml: a..b: a value's address is written `a.b`, a list element's `a.b[="x"]`, a table's in a keyed list `a.b[name="x"]`, a value's in that table `a.b[name="x"].c`
error: .gens/state.ncl: m.toml: kit: an origin is written package/path
error: edited.25/.gens/state.ncl: Deser(Other("hash is not 64 hex digits"))
```

A file is recorded as written whole or by its values, never both:

```scrut
$ mkdir -p both/.gens && echo '{ own.outputs."m.toml" = "a = 1\n" }' > both/gens.ncl && gens -C both sync && cp both/.gens/state.ncl whole.ncl
m.toml: created, from no registry entry
```

```scrut
$ for beside in '{}' "{ record = { scheme = 'meros-1, entries = { a = { owned = \"$(printf '%064d' 0)\" } } } }" '{ origins = { a = "own/own.a" } }' '{ created = true }'; do cp whole.ncl both/.gens/state.ncl; amend both "values (fun written => written & $beside)"; gens -C both sync --check 2>&1 && echo aligned; done
aligned
error: .gens/state.ncl: m.toml: recorded both as a file written whole and by its values
error: .gens/state.ncl: m.toml: recorded both as a file written whole and by its values
error: .gens/state.ncl: m.toml: recorded both as a file written whole and by its values
[1]
```
