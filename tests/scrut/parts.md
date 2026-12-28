---
shell: tests/scrut/fixture
---

# Packages and their fields

A project merges whole packages. A field of one, merged by itself, loses its name and leaves the
rest of the package out, so gens refuses it and names the package to merge.

The registry's git package holds two records, one of them reading itself by name.

```scrut
$ load loqui
```

## A field merged by itself

Each is named with its line, at any depth, before anything is evaluated or written.

```scrut
$ load app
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
$ load app.no-hook-part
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
$ load forms && gens -C forms sync 2>&1 | sed 's,of /.*/loqui/,of loqui/,'
error: gens.ncl merges a field of a package by itself: the outputs of loqui/git/main.ncl:5 belong to no package; merge the whole package, or take the field under its name
```

```scrut
$ load forms.by-registry && gens -C forms sync 2>&1 | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ load forms.by-import && gens -C forms sync 2>&1 | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ load forms.annotated && gens -C forms sync 2>&1 | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ load forms.by-file && gens -C forms sync 2>&1 | cut -d: -f1,2
error: gens.ncl merges a field of a package by itself
```

```scrut
$ load forms.named && gens -C forms sync 2>&1 | cut -d, -f1
hk.json#hooks.pre-commit.steps.fmt.check: created "mise fmt --check"
ruff.json#line-length: created 100
```

## A field read as a value

A path below a package stays a value anywhere but in the chain of `&`.

```scrut
$ load app.own-check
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
$ mkdir nested && load deep
```

```scrut
$ gens -C nested init --path ../deep deep.presets.strict
gens.ncl: created
lint.json#level: created "deny", from no registry entry
```
