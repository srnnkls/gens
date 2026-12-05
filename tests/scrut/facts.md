# Facts

A package reads the project through gens's core library: `gens.files` holds the text of each file
a registry's Nickel names literally, and `gens.facts` what the core library parses from them, as
`gens.facts.go.module` from `go.mod`.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

```scrut
$ golang="$PWD/golang" && mkdir -p "$golang/go" && echo '{ name = "golang", packages.go = "go" }' >"$golang/gens.ncl" && cat >"$golang/go/main.ncl" <<'NCL'
> let gens = import gens in
> {
>   go =
>     gens.defaults { lint.timeout = "5m" }
>     & {
>       module | String | default = gens.facts.go.module,
>       outputs = { "golangci.json" = { prefix = go.module, timeout = go.lint.timeout } },
>     },
> }
> NCL
```

## A fact a package defaults to

The module comes from `go.mod`, and lineage names where the package reads it.

```scrut
$ mkdir -p "$PWD/app" && printf 'module example.com/app // the app\n\ngo 1.24\n' >"$PWD/app/go.mod" && run gens init "$PWD/app" --path ../golang go && grep prefix "$PWD/app/golangci.json"
gens.ncl: created
golangci.json#prefix: created ← go.module @ golang
golangci.json#timeout: created ← go.lint.timeout @ golang
  "prefix": "example.com/app",
```

A plain field in `gens.ncl` overrides the fact.

```scrut
$ printf '& { go.module = "example.com/other" }\n' >>"$PWD/app/gens.ncl" && run gens sync "$PWD/app"
golangci.json#prefix: replaced ← go.module @ golang, set in gens.ncl
```

A project without `go.mod` sets the module itself, or the sync fails naming the fact.

```scrut
$ mkdir -p "$PWD/bare" && run gens init "$PWD/bare" --path ../golang go | head -n 1
error: missing field `module`
```

```scrut
$ run gens init "$PWD/bare" --path ../golang go --set go.module=example.com/bare | head -n 2
gens.ncl: created
golangci.json#prefix: created ← go.module @ golang, set in gens.ncl
```

## Facts inside `gens.defaults`

`gens.defaults` reads every value it marks, so a fact there would fail even where the project
overrides it; gens refuses it.

```scrut
$ sed -i.bak 's/gens.defaults { lint.timeout = "5m" }/gens.defaults { lint.timeout = "5m", module = gens.facts.go.module }/' "$golang/go/main.ncl" && run gens sync "$PWD/bare"
error: registry golang: go/main.ncl: `gens.defaults` would read `gens.facts` even where a project overrides the value; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ mv "$golang/go/main.ncl.bak" "$golang/go/main.ncl"
```

## A registry's own facts

A registry reads any file of the project through `gens.files`, by its literal name; one the
project lacks is absent.

```scrut
$ versioned="$PWD/versioned" && mkdir -p "$versioned/release" && echo '{ name = "versioned", packages.release = "release" }' >"$versioned/gens.ncl" && cat >"$versioned/release/main.ncl" <<'NCL'
> let gens = import gens in
> {
>   release = {
>     version
>       | String
>       | default =
>         if std.record.has_field "VERSION" gens.files then
>           std.string.trim gens.files."VERSION"
>         else
>           "0.0.0",
>     outputs = { "release.json" = { version = release.version } },
>   },
> }
> NCL
```

```scrut
$ mkdir -p "$PWD/tool" && echo 1.4.2 >"$PWD/tool/VERSION" && run gens init "$PWD/tool" --path ../versioned release | tail -n 1 && grep version "$PWD/tool/release.json"
release.json#version: created ← release.version @ versioned
  "version": "1.4.2"
```
