---
shell: tests/scrut/fixture
---

# Packages and their fields

A project merges whole packages. A field of one, merged by itself, loses its name and leaves the
rest of the package out, so gens refuses it and names the package to merge.

The registry's git package holds two records, one of them reading itself by name.

```scrut
$ mkdir -p loqui/git loqui/python app && cat > loqui/gens.ncl <<'NCL'
> { name = "loqui", packages = { git = "git", python = "python" } }
> NCL
```

```scrut
$ cat > loqui/git/main.ncl <<'NCL'
> let gens = import gens in
> {
>   hk =
>     gens.defaults { hooks.pre-commit.steps.fmt.check = "mise fmt --check" }
>     & { outputs."hk.json" = { hooks = hk.hooks } },
>   gh-settings =
>     gens.defaults { squash = true }
>     & { outputs."settings.json" = { squash = gh-settings.squash } },
> }
> NCL
```

```scrut
$ cat > loqui/python/main.ncl <<'NCL'
> let gens = import gens in
> { ruff = gens.defaults { line-length = 100 } & { outputs."ruff.json" = { line-length = ruff.line-length } } }
> NCL
```

## A field merged by itself

Each is named with its line, at any depth, before anything is evaluated or written.

```scrut
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & loqui.git.hk
> & loqui.python
> & loqui.git.hk.hooks.pre-commit
> NCL
```

```scrut
$ gens -C app sync 2>&1
error: gens.ncl merges fields of packages:
  loqui.git.hk, merged in gens.ncl:3: a field of git, not a package; merge loqui.git
  loqui.git.hk.hooks.pre-commit, merged in gens.ncl:5: a field of git, not a package; merge loqui.git
[1]
```

```scrut
$ gens -C app sync --check 2>&1 | head -n 1
error: gens.ncl merges fields of packages:
```

```scrut
$ ls -A app
gens.ncl
```

## `gens init` with a field

It fails and leaves `gens.ncl` as it was, in a project that has one and in a new one.

```scrut
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & loqui.python
> NCL
> cp app/gens.ncl before.ncl
```

```scrut
$ gens -C app init loqui.git.hk 2>&1
error: gens.ncl merges fields of packages:
  loqui.git.hk, merged in gens.ncl:4: a field of git, not a package; merge loqui.git
gens.ncl is left as it was
[1]
```

```scrut
$ cmp before.ncl app/gens.ncl && ls -A app
gens.ncl
```

```scrut
$ mkdir fresh && gens -C fresh init --path ../loqui loqui.git.hk 2>&1
error: gens.ncl merges fields of packages:
  loqui.git.hk, merged in gens.ncl:10: a field of git, not a package; merge loqui.git
gens.ncl is left as it was
[1]
```

```scrut
$ ls -A fresh
```

## A field merged in another way

Through a `let`, another name of the registry or an imported file, the merge names no package. The
field's `outputs` tell it apart: they lie beside the packages.

```scrut
$ mkdir forms && merged() { printf '%s\n' 'let l = import loqui in' 'let part = l.git.hk in' '{ registries.loqui.path = "../loqui" }' "& l.python & $1" > forms/gens.ncl && gens -C forms sync 2>&1 | sed 's,of /.*/loqui/,of loqui/,'; }
```

```scrut
$ merged part
error: gens.ncl merges a field of a package by itself: the outputs of loqui/git/main.ncl:5 belong to no package; merge the whole package, or take the field under its name
```

```scrut
$ merged l.git.hk | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ merged '(import loqui).git.hk' | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ merged '(part | { .. })' | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ echo '(import loqui).git.hk' > forms/shared.ncl && merged '(import "shared.ncl")' | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ merged '{ hk = part }' | cut -d, -f1
hk.json#hooks.pre-commit.steps.fmt.check: created "mise fmt --check"
ruff.json#line-length: created 100
```

## A field read as a value

A path below a package stays a value anywhere but in the chain of `&`.

```scrut
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> let steps = loqui.git.hk.hooks.pre-commit.steps in
> { registries.loqui.path = "../loqui" }
> & loqui.python
> & {
>   ruff.line-length = 88,
>   own = { check = steps.fmt.check, outputs."own.json" = { check = own.check } },
>   gh-settings = loqui.git.gh-settings,
> }
> NCL
```

```scrut
$ gens -C app sync 2>&1 | cut -d, -f1
own.json#check: created "mise fmt --check"
ruff.json#line-length: created 88
settings.json#squash: created true
```

## A registry without `packages`

A registry naming its entries in a `main.ncl` of its own may nest them, and gens cannot tell an
entry there from a field of one.

```scrut
$ mkdir deep nested && echo '{ name = "deep" }' > deep/gens.ncl && cat > deep/main.ncl <<'NCL'
> { presets.strict = { lint = { level | default = "deny", outputs."lint.json" = { level = lint.level } } } }
> NCL
```

```scrut
$ gens -C nested init --path ../deep deep.presets.strict
gens.ncl: created
lint.json#level: created "deny", from no registry entry
```
