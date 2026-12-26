---
shell: tests/scrut/fixture
---

# A package taken as a field

A project takes one package out of an entry as a field. gens credits it to the registry, as it does
an entry merged whole.

The entry's hk package is a part: a file that names its own fields and not itself.

```scrut
$ mkdir -p loqui/git app && echo '{ name = "loqui", packages.git = "git" }' > loqui/gens.ncl
```

```scrut
$ cat > loqui/git/main.ncl <<'NCL'
> { hk = import "hk.ncl", merges = { squash | default = true, outputs."merges.json" = { squash = merges.squash } } }
> & { limits = { depth | default = 3 } }
> NCL
```

```scrut
$ cat > loqui/git/hk.ncl <<'NCL'
> let gens = import gens in
> {
>   inputs.shell | String,
>   mise = gens.defaults { tools.hk = "2.14.0", hooks.postinstall = "hk install" },
>   gate | default = "strict",
>   steps = gens.defaults { fmt.check = "mise fmt --check" },
>   outputs =
>     let checks = std.record.values steps in
>     {
>       "mise.toml" = mise,
>       "hk.json" = { include gate, shell = inputs.shell, steps = gens.freeze checks },
>       "hk.pkl" = "%{gate}: %{std.serialize 'Json checks}\n",
>     },
> }
> NCL
```

## Its credit

```scrut
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & {
>   hk = loqui.git.hk & { inputs.shell = "bash", gate = "loose" },
>   merges = loqui.git.merges,
> }
> NCL
```

```scrut
$ gens -C app sync
hk.json#gate: created "loose", set in gens.ncl:4
hk.json#shell: created "bash", set in gens.ncl:4
hk.json#steps: created [{"check": "mise fmt --check"}], loqui default
hk.pkl: created, set through the package, from values the project sets
merges.json#squash: created true, loqui default
mise.toml#hooks.postinstall: created "hk install", loqui default
mise.toml#tools.hk: created "2.14.0", loqui default
```

```scrut
$ gens -C app trace 'mise.toml#tools.hk'
mise.toml#tools.hk = "2.14.0"
  as gens wrote it
  default  "2.14.0", loqui git/hk.ncl:4
  path     hk.mise.tools.hk, kept in sync
```

```scrut
$ gens -C app trace 'hk.json#gate'
hk.json#gate = "loose"
  as gens wrote it
  set in   gens.ncl:4
  default  "strict", loqui git/hk.ncl:5
  path     hk.gate, kept in sync
```

```scrut
$ gens -C app trace 'hk.json#shell'
hk.json#shell = "bash"
  as gens wrote it
  set in   gens.ncl:4
  default  none, an input the project sets; loqui
  path     hk.inputs.shell, kept in sync
```

```scrut
$ gens -C app trace 'hk.json#steps'
hk.json#steps = [{"check": "mise fmt --check"}]
  as gens wrote it
  default  [{"check": "mise fmt --check"}], loqui
  path     computed from hk.steps, frozen as one value
```

```scrut
$ gens -C app trace hk.pkl
hk.pkl, written whole
  as gens wrote it
  set by   the package, from values the project sets
  default  loqui git/hk.ncl:12
  path     hk.outputs."hk.pkl", kept in sync
```

```scrut
$ gens -C app trace 'merges.json#squash'
merges.json#squash = true
  as gens wrote it
  default  true, loqui git/main.ncl:1
  path     merges.outputs."merges.json".squash, kept in sync
```

A package of the project's own has no registry behind it.

```scrut
$ mkdir own && cat > own/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & {
>   merges = loqui.git.merges,
>   own = { v = 1, outputs."own.json" = { v = own.v } },
> }
> NCL
```

```scrut
$ gens -C own sync
merges.json#squash: created true, loqui default
own.json#v: created 1, from no registry entry
```

## Under a name of the project's own

The registry stays behind it, also beside the entry merged whole.

```scrut
$ mkdir named && cat > named/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & { hooks = loqui.git.hk & { inputs.shell = "bash", gate = "loose" } }
> NCL
```

```scrut
$ gens -C named sync
hk.json#gate: created "loose", set in gens.ncl:3
hk.json#shell: created "bash", set in gens.ncl:3
hk.json#steps: created [{"check": "mise fmt --check"}], loqui default
hk.pkl: created, set through the package, from values the project sets
mise.toml#hooks.postinstall: created "hk install", loqui default
mise.toml#tools.hk: created "2.14.0", loqui default
```

```scrut
$ gens -C named trace 'mise.toml#tools.hk'
mise.toml#tools.hk = "2.14.0"
  as gens wrote it
  default  "2.14.0", loqui git/hk.ncl:4
  path     hooks.mise.tools.hk, kept in sync
```

```scrut
$ sed -i.bak 's/hk install/npm ci/' named/mise.toml && gens -C named sync --keep
mise.toml#hooks.postinstall: kept in gens.ncl as hooks.mise.hooks.postinstall
```

```scrut
$ mkdir both && cat > both/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui", hk.inputs.shell = "bash" }
> & loqui.git
> & { crawl = loqui.git.limits & { outputs."crawl.json" = { depth = crawl.depth } } }
> NCL
```

```scrut
$ gens -C both sync | grep crawl
crawl.json#depth: created 3, set through the package, from values the project sets
```

## A package that reads itself by name

Taken out, it goes on writing the registry's value whatever `gens.ncl` sets beside it, so there is
nothing for `--keep` to write, under its own name or another.

```scrut
$ mkdir frozen && taken() { printf '%s\n' 'let loqui = import loqui in' '{ registries.loqui.path = "../loqui" }' "& $1" > frozen/gens.ncl && echo '{ "squash": false }' > frozen/merges.json && gens -C frozen sync --keep 2>&1; cat frozen/merges.json; }
```

```scrut
$ taken '{ merges = loqui.git.merges }'
merges.json#squash: conflict, false set outside gens; gens would write true, loqui default; --replace replaces it
{ "squash": false }
```

```scrut
$ taken '{ rules = loqui.git.merges }'
merges.json#squash: conflict, false set outside gens; gens would write true, loqui default; --replace replaces it
{ "squash": false }
```

## A value of its own that a file holds otherwise

A name in a part's `outputs` is the part's own field, so `--keep` writes the value there.

```scrut
$ mkdir held && printf '[hooks]\npostinstall = "npm ci"\n' > held/mise.toml && cat > held/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui", hk.inputs.shell = "bash" }
> & loqui.git
> NCL
```

```scrut
$ gens -C held sync 2>&1
hk.json#gate: created "strict", loqui default
hk.json#shell: created "bash", set in gens.ncl:2
hk.json#steps: created [{"check": "mise fmt --check"}], loqui default
hk.pkl: created, loqui default
merges.json#squash: created true, loqui default
mise.toml#hooks.postinstall: conflict, "npm ci" set outside gens; gens would write "hk install", loqui default; --keep keeps it, --replace replaces it
mise.toml#tools.hk: created "2.14.0", loqui default
[1]
```

```scrut
$ gens -C held sync --keep
mise.toml#hooks.postinstall: kept in gens.ncl as hk.mise.hooks.postinstall
hk.json#gate: created "strict", loqui default
hk.json#shell: created "bash", set in gens.ncl:2
hk.json#steps: created [{"check": "mise fmt --check"}], loqui default
hk.pkl: created, loqui default
merges.json#squash: created true, loqui default
mise.toml#tools.hk: created "2.14.0", loqui default
```

```scrut
$ cat held/gens.ncl
let loqui = import loqui in
{ registries.loqui.path = "../loqui", hk.inputs.shell = "bash" }
& loqui.git
& {
  hk = {
    mise = {
      hooks = {
        postinstall = "npm ci",
      },
    },
  },
}
```

```scrut
$ gens -C held sync --check && cat held/mise.toml
[hooks]
postinstall = "npm ci"

[tools]
hk = "2.14.0"
```

## A package written whole into its file

Taken as a field, it leaves its `outputs` out of the file as a merged one does, unmarked, with
settings beside it or without. A package that holds itself in what it writes is an error naming it,
also where another entry took it from its file.

```scrut
$ mkdir -p tools/{ruff,again,held} whole && cat > tools/gens.ncl <<'NCL'
> { name = "tools", packages = { ruff = "ruff", again = "again", held = "held" } }
> NCL
```

```scrut
$ cat > tools/ruff/main.ncl <<'NCL'
> let gens = import gens in
> { needed | String, ruff = gens.defaults { line-length = 100 } & { outputs = { "ruff.toml" = ruff } } }
> NCL
```

```scrut
$ echo '{ ruff = (import "../ruff/main.ncl").ruff }' > tools/again/main.ncl && cat > tools/held/main.ncl <<'NCL'
> let gens = import gens in
> {
>   ty =
>     gens.defaults { rules.all = "error" }
>     & { held | default = { by = [ty] }, outputs = { "ty.toml" = ty } },
> }
> NCL
```

```scrut
$ takes() { printf 'let tools = import tools in\n{ registries.tools.path = "../tools" }\n& %s\n' "$1" > whole/gens.ncl && gens -C whole sync 2>&1; }
```

```scrut
$ takes '{ ruff = tools.ruff.ruff }' && cat whole/ruff.toml
ruff.toml#line-length: created 100, tools default
line-length = 100
```

```scrut
$ takes '{ ruff = tools.ruff.ruff & { line-length = 120 } }' && cat whole/ruff.toml
line-length = 100
```

```scrut
$ takes 'tools.again'
error: ruff holds itself without end, at ruff.outputs."ruff.toml".outputs."ruff.toml".outputs."ruff.toml"…
[1]
```

```scrut
$ takes 'tools.held'
error: ty holds itself without end, at ty.outputs."ty.toml".held.by."0".held…
[1]
```

```scrut
$ takes '{ ty = tools.held.ty }'
error: ty holds itself without end, at ty.outputs."ty.toml".held.by."0".held…
[1]
```

```scrut
$ takes 'tools.held & { ty.held = "nothing" }' && cat whole/ty.toml
ruff.toml#line-length: removed 100, tools default
ty.toml#held: created "nothing", set in gens.ncl:3
ty.toml#rules.all: created "error", set through the package, from values the project sets
held = "nothing"

[rules]
all = "error"
```
