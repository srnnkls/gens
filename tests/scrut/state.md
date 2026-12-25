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
m.toml#rules[id="one"]: created { id = "one", level = "warn" }, kit default
m.toml#t.c: created 3, kit default
# Written by gens sync: what it wrote into each file, and where each value came from.
{
  "m.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        a = { owned = "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b" },
        "names[=\"x\"]" = { owned = "ba2df4903a2c14e86dc3bcca58911b44ac1d2514b7227bf6eb08cfb978f55a1b" },
        "rules[id=\"one\"]" = { owned = "65be9cdcd5b786426b266b180d17be57f37d4afc0855d5b4978d8e78d11f80a6" },
        "t.c" = { owned = "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce" },
      },
      containers = [
        "names",
        "rules",
        "t",
      ],
    },
    origins = {
      a = "kit/kit.a",
      "names[=\"x\"]" = "kit/kit.names",
      "rules[id=\"one\"]" = "kit/kit.outputs.\"m.toml\".rules.one",
      "t.c" = "kit/kit.c",
    },
    registries = {
      kit = {
        registry = "kit",
      },
    },
    containers = {
      names = 'Set,
      rules = { Keyed = "id" },
      t = 'Members,
    },
    created = true,
  },
}
```

Each file below is that one with an edit. `without` takes a line out of a table, `with` puts one
in, and `check` asks what a sync would do.

```scrut
$ without() { printf 's/(%s = \{.*?)\\n +\\Q%s\\E = [^\\n]*/$1/s' "$1" "$2"; }
```

```scrut
$ with() { printf 's/(%s = \{)/$1\\n%s,/' "$1" "$2"; }
```

```scrut
$ edited() { at="edited.$((++edits))"; cp -R base "$at" && perl -0pi -e "$1" "$at/.gens/state.ncl"; if cmp -s base/.gens/state.ncl "$at/.gens/state.ncl"; then echo "changes nothing: $1"; fi; }
```

```scrut
$ check() { for edit; do edited "$edit"; gens -C "$at" sync --check 2>&1 && echo aligned; done; }
```

## A value without an origin

It is gens's all the same:

```scrut
$ check 's/origins = \{.*?\n    \},/origins = {},/s' "$(without origins a)" "$(without origins '"names[=\"x\"]"')"
aligned
aligned
aligned
```

```scrut
$ edited "$(without origins a)"; gens -C "$at" trace 'm.toml#a'; perl -pi -e 's/a = kit.a,//' kit/main.ncl; cp -R "$at" dropped && gens -C dropped trace 'm.toml#a'; gens -C dropped sync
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

gens wrote nothing there, so it says nothing of it, and the next sync leaves it out:

```scrut
$ check "$(with origins 'zz = "kit\/kit.zz"')" "$(with origins '"a.b" = "kit\/kit.a.b"')" "$(with origins '"t.\\"c\\"" = "kit\/kit.other"')"
aligned
aligned
aligned
```

```scrut
$ edited "$(with origins 'zz = "kit\/kit.zz"')"; gens -C "$at" sync && cmp base/.gens/state.ncl "$at/.gens/state.ncl"
```

Where a value has none of its own, the origin of the table around it is the next best:

```scrut
$ edited "s/\"t.c\" = \"kit.kit.c\"/t = \"kit\/kit.t\"/"; sed 's|t = { c = kit.c },||' kit/main.ncl > fewer.ncl; mkdir fewer && mv fewer.ncl fewer/main.ncl; perl -pi -e 's|\.\./kit|../fewer|' "$at/gens.ncl"; gens -C "$at" trace 'm.toml#t.c'
m.toml#t.c = 3
  as gens wrote it; no package writes it any more, so gens removes it
  path  kit.t, kept in sync
```

A value whose entry is gone is the project's:

```scrut
$ edited "$(without entries a)"; gens -C "$at" trace 'm.toml#a'; gens -C "$at" sync; grep -c 'a = ' "$at/.gens/state.ncl"
m.toml#a = 1
  holds what gens writes, but gens did not write it
  default  1, kit main.ncl:3
  path     kit.a, kept in sync
  to have gens keep it in sync, run gens sync --adopt
0
[1]
```

```scrut
$ for edit in "s/entries = \{.*?\n      \},/entries = {},/s" "s/'meros-1/'meros-9/"; do edited "$edit"; gens -C "$at" trace m.toml; gens -C "$at" sync; tail -n 1 "$at/.gens/state.ncl"; done
m.toml: 4 values
  created by gens; it goes once nothing gens wrote is left
  a                = 1                               default, kit main.ncl:3; holds what gens writes, but gens did not write it
  names            "x"                               default, kit main.ncl:5; holds what gens writes, but gens did not write it
  rules[id="one"]  = { id = "one", level = "warn" }  default, kit main.ncl:6; holds what gens writes, but gens did not write it
  t.c              = 3                               default, kit main.ncl:4; holds what gens writes, but gens did not write it
  a = 1: to have gens keep it in sync, run gens sync --adopt
  names "x": to have gens keep it in sync, run gens sync --adopt
  rules[id="one"] = { id = "one", level = "warn" }: to have gens keep it in sync, run gens sync --adopt
  t.c = 3: to have gens keep it in sync, run gens sync --adopt
{}
m.toml: 4 values
  created by gens; it goes once nothing gens wrote is left
  a                = 1                               default, kit main.ncl:3; holds what gens writes, but gens did not write it
  names            "x"                               default, kit main.ncl:5; holds what gens writes, but gens did not write it
  rules[id="one"]  = { id = "one", level = "warn" }  default, kit main.ncl:6; holds what gens writes, but gens did not write it
  t.c              = 3                               default, kit main.ncl:4; holds what gens writes, but gens did not write it
  a = 1: to have gens keep it in sync, run gens sync --adopt
  names "x": to have gens keep it in sync, run gens sync --adopt
  rules[id="one"] = { id = "one", level = "warn" }: to have gens keep it in sync, run gens sync --adopt
  t.c = 3: to have gens keep it in sync, run gens sync --adopt
{}
```

A comment gens wrote beside such a value is still gens's to replace:

```scrut
$ mkdir commented && printf '# the name\nname: ci\n' > commented/data.yml && echo '{ ci.outputs."ci.yml".name = (import "data.yml").name }' > commented/gens.ncl && gens -C commented sync && cat commented/ci.yml
ci.yml#name: created "ci", from no registry entry
# the name
name: ci
```

```scrut
$ perl -0pi -e 's/entries = \{.*?\n      \},/entries = {},/s' commented/.gens/state.ncl && printf '# its name\nname: cd\n' > commented/data.yml && gens -C commented sync --replace && cat commented/ci.yml
ci.yml#name: "ci" → "cd", from no registry entry
# its name
name: cd
```

## Flags

`adopted` and `sources` tell more of a value with an origin, and nothing of any other:

```scrut
$ for flags in 'adopted = ["a"]' 'adopted = ["zz", "a..b"]' "sources = { a = 'project }" "sources = { zz = 'project }"; do edited "s/    origins = \{/    $flags,\n    origins = {/"; gens -C "$at" trace 'm.toml#a' | sed -n 2p; done
  adopted by gens as the file held it
  as gens wrote it
  as gens wrote it
  as gens wrote it
```

```scrut
$ edited "s/    origins = \{/    adopted = [\"a\"],\n    origins = {/; $(without origins a)"; gens -C "$at" trace 'm.toml#a' | sed -n 2p
  as gens wrote it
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

## What is refused

A value has one spelling, and an origin a package:

```scrut
$ check "s/\"t.c\" = \{/\"t.\\\\\"c\\\\\"\" = {/" "$(with entries '"a..b" = { owned = "00" }')" "$(with origins '"a..b" = "kit\/kit.a"')" "$(with origins 'zz = "kit"')" 's/owned = "6b/owned = "zz/' 2>&1 | sed "s|$(pwd -P)/||"
error: edited.18/.gens/state.ncl: Deser(Other("`t.\"c\"` is not a canonical unit key"))
error: edited.19/.gens/state.ncl: Deser(Other("`a..b` is not a canonical unit key"))
error: .gens/state.ncl: m.toml: a..b: a value's address is written `a.b`, a list element's `a.b[="x"]`, a table's in a keyed list `a.b[name="x"]`
error: .gens/state.ncl: m.toml: kit: an origin is written package/path
error: edited.22/.gens/state.ncl: Deser(Other("hash is not 64 hex digits"))
```
