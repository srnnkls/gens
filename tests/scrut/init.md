# gens init

`gens init` writes a project's `gens.ncl`, declaring one registry by the name its manifest gives
it and merging packages from it, then syncs. Run again, it appends more packages.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

```scrut
$ tools="$PWD/tools" && mkdir -p "$tools" && echo '{ name = "tools" }' >"$tools/manifest.ncl" && cat >"$tools/main.ncl" <<'NCL'
> {
>   format = { rustfmt = { width | default = 90, outputs = { "rustfmt.toml" = { max_width = rustfmt.width } } } },
>   taplo = { taplo = { indent | default = "  ", outputs = { "taplo.toml" = { formatting = { indent_string = taplo.indent } } } } },
> }
> NCL
```

## A new project

A local registry is declared by its directory, as given, and a bare package is one of its.

```scrut
$ run gens init "$project" --path "$tools" format && normalize <"$project/gens.ncl"
gens.ncl: created
rustfmt.toml#max_width: created ← rustfmt.width @ tools
let tools = import tools in
{
  registries = {
    tools = {
      path = "<ROOT>/tools",
    },
  },
}
& tools.format
```

The same init again changes nothing.

```scrut
$ run gens init "$project" --path "$tools" tools.format && echo aligned
aligned
```

## More packages

A package `gens.ncl` does not merge yet is appended; the registry needs no flags again.

```scrut
$ run gens init "$project" tools.taplo && tail -n 2 "$project/gens.ncl"
gens.ncl: replaced
taplo.toml#formatting.indent_string: created ← taplo.indent @ tools
& tools.format
& tools.taplo
```

A package the registry lacks fails the sync and leaves `gens.ncl` and `gens.lock` as they were.

```scrut
$ cp "$project/gens.ncl" "$PWD/before.ncl" && run gens init "$project" tools.missing | tail -n 1; cmp "$PWD/before.ncl" "$project/gens.ncl" && echo unchanged
gens.ncl is left as it was
unchanged
```

A registry `gens.ncl` declares otherwise, or does not import, is refused.

```scrut
$ cp -R "$tools" "$PWD/elsewhere" && run gens init "$project" --path ../elsewhere taplo
error: gens.ncl declares registry tools differently; change it there
[1]
```

```scrut
$ run gens init "$project" loqui.rust
error: loqui.rust: gens.ncl imports no registry loqui; declare it under `registries` and bind it with `let loqui = import loqui in`
[1]
```

## A git registry

A git registry is declared with its revision, and pinned in `gens.lock`.

```scrut
$ loqui_repo && mkdir -p "$PWD/fetched" && run gens init "$PWD/fetched" --git "$loqui_git" --branch main rust | outcomes && normalize <"$PWD/fetched/gens.ncl" && grep -c 'commit =' "$PWD/fetched/gens.lock"
  23 Cargo.toml created
  10 deny.toml created
   1 gens.ncl created
   3 rust-toolchain.toml created
   4 rustfmt.toml created
let loqui = import loqui in
{
  registries = {
    loqui = {
      git = "<ROOT>/loqui-git",
      branch = "main",
    },
  },
}
& loqui.rust
2
```

A project without `gens.ncl` needs its registry declared, a bare package needs one to belong to,
and a registry declared by a forge's short form needs a forge gens knows.

```scrut
$ mkdir -p "$PWD/bare" && run gens init "$PWD/bare" loqui.rust
error: the project holds no gens.ncl yet; declare its registry with --git or --path
[1]
```

```scrut
$ run gens init "$PWD/bare" rust
error: rust: name its registry, as `loqui.rust`, or declare one with --git or --path
[1]
```

```scrut
$ run gens init "$PWD/bare" --git gitea:srnnkls/loqui rust
error: `gitea:srnnkls/loqui` is neither a URL nor a forge's short form, as `github:owner/repo`; the forges are `bitbucket:`, `codeberg:`, `github:`, `gitlab:`, `sr.ht:`
[1]
```

A registry whose manifest gives no name is refused.

```scrut
$ mkdir -p "$PWD/nameless" && echo '{ format = {} }' >"$PWD/nameless/main.ncl" && run gens init "$PWD/bare" --path ../nameless format
error: <ROOT>/bare/../nameless: the registry names itself in manifest.ncl, as `name = "loqui"`
[1]
```
