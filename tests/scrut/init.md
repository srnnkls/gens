# gens init

`gens init` writes a project's `gens.ncl`, declaring one registry by the name its manifest gives
it and merging packages from it, then syncs. Run again, it appends more packages.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

The `tools` registry names itself in its `gens.ncl` and holds two entries in its `main.ncl`.

```scrut
$ mkdir -p tools && echo '{ name = "tools" }' > tools/gens.ncl
```

```scrut
$ cat > tools/main.ncl <<'NCL'
> {
>   format = {
>     rustfmt = {
>       width | default = 90,
>       outputs = { "rustfmt.toml" = { max_width = rustfmt.width } },
>     },
>   },
>   taplo = {
>     taplo = {
>       indent | default = "  ",
>       outputs = { "taplo.toml" = { formatting = { indent_string = taplo.indent } } },
>     },
>   },
> }
> NCL
```

## A new project

A local registry is declared by its directory, as given, and a bare package is one of its.

```scrut
$ gens init "$project" --path "$PWD/tools" format
gens.ncl: created
rustfmt.toml#max_width: created ← rustfmt.width @ tools
```

```scrut
$ cat "$project/gens.ncl"
let tools = import tools in
{
  registries = {
    tools = {
      path = "*/tools", (glob)
    },
  },
}
& tools.format
```

The same init again changes nothing.

```scrut
$ gens init "$project" --path "$PWD/tools" tools.format
```

## More packages

A package `gens.ncl` does not merge yet is appended; the registry needs no flags again.

```scrut
$ gens init "$project" tools.taplo
gens.ncl: replaced
taplo.toml#formatting.indent_string: created ← taplo.indent @ tools
```

```scrut
$ tail -n 2 "$project/gens.ncl"
& tools.format
& tools.taplo
```

A package the registry lacks fails the sync and leaves `gens.ncl` as it was.

```scrut
$ cp "$project/gens.ncl" before.ncl
```

```scrut
$ gens init "$project" tools.missing 2>&1 | tail -n 1
gens.ncl is left as it was
```

```scrut
$ cmp before.ncl "$project/gens.ncl" && echo unchanged
unchanged
```

A registry `gens.ncl` declares otherwise is refused, and so is one it does not import.

```scrut
$ cp -R tools elsewhere
```

```scrut
$ gens init "$project" --path ../elsewhere taplo 2>&1
error: gens.ncl declares registry tools differently; change it there
[1]
```

```scrut
$ gens init "$project" loqui.rust 2>&1
error: loqui.rust: gens.ncl imports no registry loqui; declare it under `registries` and bind it with `let loqui = import loqui in`
[1]
```

## A git registry

A git registry is declared with its revision and pinned in `gens.lock`.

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
$ mkdir fetched
```

```scrut
$ gens init fetched --git "$PWD/loqui-git" --branch main rust | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c
  23 Cargo.toml created
  10 deny.toml created
   1 gens.ncl created
   3 rust-toolchain.toml created
   4 rustfmt.toml created
```

```scrut
$ cat fetched/gens.ncl
let loqui = import loqui in
{
  registries = {
    loqui = {
      git = "*/loqui-git", (glob)
      branch = "main",
    },
  },
}
& loqui.rust
```

```scrut
$ grep -c 'commit =' fetched/gens.lock
2
```

## Declaring the registry

A project without `gens.ncl` needs its registry declared.

```scrut
$ mkdir bare && gens init bare loqui.rust 2>&1
error: the project holds no gens.ncl yet; declare its registry with --git or --path
[1]
```

A bare package needs a registry to belong to.

```scrut
$ gens init bare rust 2>&1
error: rust: name its registry, as `loqui.rust`, or declare one with --git or --path
[1]
```

A forge's short form needs a forge gens knows.

```scrut
$ gens init bare --git gitea:srnnkls/loqui rust 2>&1
error: `gitea:srnnkls/loqui` is neither a URL nor a forge's short form, as `github:owner/repo`; the forges are `bitbucket:`, `codeberg:`, `github:`, `gitlab:`, `sr.ht:`
[1]
```

A registry whose manifest gives no name is refused.

```scrut
$ mkdir nameless && echo '{ format = {} }' > nameless/main.ncl
```

```scrut
$ gens init bare --path ../nameless format 2>&1
error: */bare/../nameless: the registry names itself in gens.ncl, as `name = "loqui"` (glob)
[1]
```

## An existing project

`--keep` keeps what a project already holds where a package declares other values: each value,
or file written whole, becomes an override in `gens.ncl` at the path its package defines it at.
A value written literally in a package's `outputs` has no such path and stays a conflict.

```scrut
$ mkdir -p styled/style && echo '{ name = "styled", packages.style = "style" }' > styled/gens.ncl
```

```scrut
$ cat > styled/style/main.ncl <<'NCL'
> {
>   rustfmt = {
>     width | default = 90,
>     notes | default = "Formatted by gens.\n",
>     outputs = {
>       "rustfmt.toml" = { max_width = rustfmt.width, hard_tabs = false },
>       "NOTES.md" = rustfmt.notes,
>     },
>   },
> }
> NCL
```

```scrut
$ mkdir existing && echo mine > existing/NOTES.md
```

```scrut
$ cat > existing/rustfmt.toml <<'TOML'
> max_width = 100
> hard_tabs = true
> TOML
```

```scrut
$ gens init existing --path ../styled style --keep
gens.ncl: created
NOTES.md: kept in gens.ncl as rustfmt.notes
rustfmt.toml#max_width: kept in gens.ncl as rustfmt.width
rustfmt.toml#hard_tabs: conflict, set outside gens; --adopt takes it over ← rustfmt.outputs."rustfmt.toml".hard_tabs @ styled
[1]
```

```scrut
$ tail -n 7 existing/gens.ncl
& styled.style
& {
  rustfmt = {
    notes = "mine\n",
    width = 100,
  },
}
```

## A registry that is a project too

A `gens.ncl` naming its registry and entries is a registry's manifest and, evaluated, a project's
declaration: the project imports itself by its own name.

```scrut
$ mkdir -p own/format
```

```scrut
$ cat > own/format/main.ncl <<'NCL'
> { rustfmt = { width | default = 90, outputs = { "rustfmt.toml" = { max_width = rustfmt.width } } } }
> NCL
```

```scrut
$ cat > own/gens.ncl <<'NCL'
> let own = import own in
> { name = "own", gens = "0.1", packages.format = "format" }
> & own.format
> & { rustfmt.width = 80 }
> NCL
```

```scrut
$ gens sync own
rustfmt.toml#max_width: created ← rustfmt.width @ own, set in gens.ncl
```

```scrut
$ cat own/rustfmt.toml
max_width = 80
```

## A value the project must set

A package declares a value without a default by its contract alone; leaving it out fails.

```scrut
$ mkdir -p need/go module && echo '{ name = "need", packages.go = "go" }' > need/gens.ncl
```

```scrut
$ cat > need/go/main.ncl <<'NCL'
> { go = { module | String, outputs = { "golangci.json" = { prefix = go.module } } } }
> NCL
```

```scrut
$ gens init module --path ../need go 2>&1 | head -n 1
error: missing definition for `module`
```

`--set` writes the value into `gens.ncl`. A value the package leaves to the project is its input,
not an override, so lineage names the package.

```scrut
$ gens init module --path ../need go --set go.module=example.com/x
gens.ncl: created
golangci.json#prefix: created ← go.module @ need
```

```scrut
$ tail -n 5 module/gens.ncl
& {
  go = {
    module = "example.com/x",
  },
}
```

## Outputs chosen by a value the project sets

A package can compute its outputs from a value the project must set: here the license's id picks
the files, written once. The project's value is the package's input, so lineage credits the
registry.

```scrut
$ mkdir -p legal/license && echo '{ name = "legal", packages.license = "license" }' > legal/gens.ncl
```

```scrut
$ cat > legal/license/main.ncl <<'NCL'
> let gens = import gens in
> {
>   license = {
>     id | std.contract.Sequence [std.enum.TagOrString, [| 'MIT, 'Apache2 |]],
>     holder | String,
>     outputs =
>       license.id
>       |> match {
>         'MIT => { "LICENSE" | gens.Seed = "MIT License, %{license.holder}\n" },
>         'Apache2 => { "LICENSE" | gens.Seed = "Apache License 2.0, %{license.holder}\n" },
>       },
>   },
> }
> NCL
```

```scrut
$ mkdir licensed && gens init licensed --path ../legal license --set license.id=MIT --set license.holder="Ada Vos"
gens.ncl: created
LICENSE: created ← license.outputs.LICENSE @ legal
```

```scrut
$ cat licensed/LICENSE
MIT License, Ada Vos
```

## A file every package adds to

Packages add to a record another package renders into one file: here each language turns on its
layer of `hooks.txt`, which the `common` package writes from the merged record. Lineage names the
expression writing the file.

```scrut
$ mkdir -p layered/common layered/rust layered/python
```

```scrut
$ cat > layered/gens.ncl <<'NCL'
> { name = "layered", packages = { common = "common", rust = "rust", python = "python" } }
> NCL
```

```scrut
$ cat > layered/common/main.ncl <<'NCL'
> {
>   hooks = {
>     layers | default = {},
>     outputs = { "hooks.txt" = std.string.join "\n" (std.record.fields hooks.layers) ++ "\n" },
>   },
> }
> NCL
```

```scrut
$ echo '{ rust = {}, hooks.layers.rust | default = true }' > layered/rust/main.ncl
```

```scrut
$ echo '{ python = {}, hooks.layers.python | default = true }' > layered/python/main.ncl
```

```scrut
$ mkdir polyglot && gens init polyglot --path ../layered common rust python
gens.ncl: created
hooks.txt: created ← std.string.join "\n" (std.record.fields hooks.layers) ++ "\n" @ layered
```

```scrut
$ cat polyglot/hooks.txt
python
rust
```
