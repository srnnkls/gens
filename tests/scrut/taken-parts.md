---
shell: tests/scrut/fixture
---

# A package taken as a field

A project takes one package out of an entry as a field of the same name. gens credits it to the
registry, as it does an entry merged whole.

The entry's hk package is a part: a file that names its own fields and not itself.

```scrut
$ mkdir -p loqui/git app && echo '{ name = "loqui", packages.git = "git" }' > loqui/gens.ncl
```

```scrut
$ cat > loqui/git/main.ncl <<'NCL'
> { hk = import "hk.ncl", merges = { squash | default = true, outputs."merges.json" = { squash = merges.squash } } }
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
  path     merges.squash, kept in sync
```

A package under another name, or of the project's own, has no registry behind it.

```scrut
$ mkdir other && cat > other/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & { rules = loqui.git.merges }
> NCL
```

```scrut
$ gens -C other sync
merges.json#squash: created true, from no registry entry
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
