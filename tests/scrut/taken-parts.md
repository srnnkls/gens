---
shell: tests/scrut/fixture
---

# A package taken as a field

A project takes one package out of an entry as a field. gens credits it to the registry, as it does
an entry merged whole.

The entry's hk package is a part: a file that names its own fields and not itself.

```scrut
$ load loqui
```

## Its credit

```scrut
$ load app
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
$ load own
```

```scrut
$ gens -C own sync
merges.json#squash: created true, loqui default
own.json#v: created 1, from no registry entry
```

## Under a name of the project's own

The registry stays behind it, also beside the entry merged whole.

```scrut
$ load named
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
$ load named.npm && gens -C named sync --keep
mise.toml#hooks.postinstall: kept in gens.ncl as hooks.mise.hooks.postinstall
```

```scrut
$ load both
```

```scrut
$ gens -C both sync | grep crawl
crawl.json#depth: created 3, set through the package, from values the project sets
```

## A package that reads itself by name

Taken out, it goes on writing the registry's value whatever `gens.ncl` sets beside it, so there is
nothing for `--keep` to write, under its own name or another.

```scrut
$ load frozen && gens -C frozen sync --keep 2>&1; cat frozen/merges.json
merges.json#squash: conflict, false set outside gens; gens would write true, loqui default; --replace replaces it
{ "squash": false }
```

```scrut
$ load frozen.other-name && gens -C frozen sync --keep 2>&1; cat frozen/merges.json
merges.json#squash: conflict, false set outside gens; gens would write true, loqui default; --replace replaces it
{ "squash": false }
```

## A value of its own that a file holds otherwise

A name in a part's `outputs` is the part's own field, so `--keep` writes the value there.

```scrut
$ load held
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
$ load tools
```

```scrut
$ load whole && gens -C whole sync 2>&1 && cat whole/ruff.toml
ruff.toml#line-length: created 100, tools default
line-length = 100
```

```scrut
$ load whole.wider && gens -C whole sync 2>&1 && cat whole/ruff.toml
line-length = 100
```

```scrut
$ load whole.again && gens -C whole sync 2>&1
error: ruff holds itself without end, at ruff.outputs."ruff.toml".outputs."ruff.toml".outputs."ruff.toml"…
[1]
```

```scrut
$ load whole.held && gens -C whole sync 2>&1
error: ty holds itself without end, at ty.outputs."ty.toml".held.by."0".held…
[1]
```

```scrut
$ load whole.held-field && gens -C whole sync 2>&1
error: ty holds itself without end, at ty.outputs."ty.toml".held.by."0".held…
[1]
```

```scrut
$ load whole.not-held && gens -C whole sync 2>&1 && cat whole/ty.toml
ruff.toml#line-length: removed 100, tools default
ty.toml#held: created "nothing", set in gens.ncl:3
ty.toml#rules.all: created "error", set through the package, from values the project sets
held = "nothing"

[rules]
all = "error"
```
