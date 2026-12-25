---
shell: tests/scrut/fixture
---

# Facts

A package reads the project through gens's core library: `gens.files` holds the text of each file
a registry's Nickel names literally, `gens.glob` the files a literal pattern matches, `gens.paths`
their paths alone, and `gens.facts` what the core library parses from them, as
`gens.facts.go.module` from `go.mod`.

The `golang` registry's go package defaults its module to the fact.

```scrut
$ mkdir -p golang/go && echo '{ name = "golang", packages.go = "go" }' > golang/gens.ncl
```

```scrut
$ cat > golang/go/main.ncl <<'NCL'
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
$ mkdir app && cat > app/go.mod <<'MOD'
> module example.com/app // the app
> 
> go 1.24
> MOD
```

```scrut
$ gens -C app init --path ../golang go
gens.ncl: created
golangci.json#prefix: created "example.com/app", golang default
golangci.json#timeout: created "5m", golang default
```

```scrut
$ grep prefix app/golangci.json
  "prefix": "example.com/app",
```

A plain field in `gens.ncl` overrides the fact.

```scrut
$ echo '& { go.module = "example.com/other" }' >> app/gens.ncl
```

```scrut
$ gens -C app sync
golangci.json#prefix: "example.com/app" → "example.com/other", set in gens.ncl:11
```

A project without `go.mod` fails, saying where the module comes from.

```scrut
$ mkdir bare && gens -C bare init --path ../golang go 2>&1 | head -n 2
error: contract broken by a value
       go.module: the project has no go.mod declaring a module; set go.module in gens.ncl
```

`--set` gives it the module instead.

```scrut
$ gens -C bare init --path ../golang go --set go.module=example.com/bare
gens.ncl: created
golangci.json#prefix: created "example.com/bare", set in gens.ncl:13
golangci.json#timeout: created "5m", golang default
```

## Facts inside `gens.defaults`

`gens.defaults` reads every value it marks, so a fact there would fail even where the project
overrides it; gens refuses it.

```scrut
$ sed -i.orig 's/{ lint.timeout = "5m" }/{ lint.timeout = "5m", module = gens.facts.go.module }/' golang/go/main.ncl
```

```scrut
$ gens -C bare sync 2>&1
error: registry golang: go/main.ncl: `gens.defaults` would read `gens.facts` even where a project overrides the value; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ mv golang/go/main.ncl.orig golang/go/main.ncl
```

## A registry's own facts

A registry reads any file of the project through `gens.files`, by a literal name: an access,
`gens.files."VERSION"`, or a lookup with `std.record.has_field` or `std.record.get_or`. A file the
project lacks is absent.

```scrut
$ mkdir -p versioned/release && echo '{ name = "versioned", packages.release = "release" }' > versioned/gens.ncl
```

```scrut
$ cat > versioned/release/main.ncl <<'NCL'
> let gens = import gens in
> {
>   release = {
>     version | String | default = std.string.trim (std.record.get_or "VERSION" "0.0.0" gens.files),
>     outputs = { "release.json" = { version = release.version } },
>   },
> }
> NCL
```

```scrut
$ mkdir tool && echo 1.4.2 > tool/VERSION
```

```scrut
$ gens -C tool init --path ../versioned release
gens.ncl: created
release.json#version: created "1.4.2", versioned default
```

```scrut
$ grep version tool/release.json
  "version": "1.4.2"
```

A name that leads out of the project, or a pattern gens cannot read, fails. gens tells of one at a
time: files first, then `gens.glob`, then `gens.paths`.

```scrut
$ mkdir leading && for read in 'gens.files."../VERSION"' 'gens.glob."/etc/*.md"' 'gens.paths."docs/***"' '[gens.paths."../*", gens.glob."docs/***"]' '[gens.paths."docs/***", gens.glob."../*"]'; do echo "let gens = import gens in { own.outputs.\"a.json\".a = $read }" > leading/gens.ncl && gens -C leading sync 2>&1; done
error: `files."../VERSION"`: gens reads files inside the project only
error: `glob."/etc/*.md"`: gens reads files inside the project only
error: `paths."docs/***"`: Pattern syntax error near position 7: wildcards are either regular `*` or recursive `**`
error: `glob."docs/***"`: Pattern syntax error near position 7: wildcards are either regular `*` or recursive `**`
error: `glob."../*"`: gens reads files inside the project only
[1]
```

## Cargo's members

`gens.facts.cargo` reads a workspace's members as Cargo does, from `gens.glob."**/Cargo.toml"`
and the paths of their binaries' sources in `gens.paths`:
`members` globs, `exclude` by path prefix unless a member is named literally, the root package,
and path dependencies. Its `binaries` are the members building a binary. The `probe` registry
writes both.

```scrut
$ mkdir -p probe/layout && echo '{ name = "probe", packages.layout = "layout" }' > probe/gens.ncl
```

```scrut
$ cat > probe/layout/main.ncl <<'NCL'
> let gens = import gens in
> {
>   layout = {
>     outputs = {
>       "members.json" = { members = gens.facts.cargo.members, binaries = gens.facts.cargo.binaries },
>     },
>   },
> }
> NCL
```

The workspace globs `crates/*` but excludes `crates/skip` and `tools`, names `tools/kept`
literally, and `crates/alpha` depends on `libs/shared` by path. `tools/kept` builds a binary from
`src/bin`, and so would `crates/skip`, were it a member.

```scrut
$ mkdir -p ws/crates/alpha/src && touch ws/crates/alpha/src/lib.rs
```

```scrut
$ cat > ws/crates/alpha/Cargo.toml <<'TOML'
> [package]
> name = "alpha"
> version = "0.1.0"
> edition = "2024"
> TOML
```

```scrut
$ mkdir -p ws/crates/skip/src && touch ws/crates/skip/src/main.rs
```

```scrut
$ cat > ws/crates/skip/Cargo.toml <<'TOML'
> [package]
> name = "skip"
> version = "0.1.0"
> edition = "2024"
> TOML
```

```scrut
$ mkdir -p ws/tools/kept/src/bin && touch ws/tools/kept/src/lib.rs ws/tools/kept/src/bin/kept.rs
```

```scrut
$ cat > ws/tools/kept/Cargo.toml <<'TOML'
> [package]
> name = "kept"
> version = "0.1.0"
> edition = "2024"
> TOML
```

```scrut
$ mkdir -p ws/libs/shared/src && touch ws/libs/shared/src/lib.rs
```

```scrut
$ cat > ws/libs/shared/Cargo.toml <<'TOML'
> [package]
> name = "shared"
> version = "0.1.0"
> edition = "2024"
> TOML
```

```scrut
$ cat >> ws/crates/alpha/Cargo.toml <<'TOML'
> 
> [dependencies]
> shared = { path = "../../libs/shared" }
> TOML
```

```scrut
$ cat > ws/Cargo.toml <<'TOML'
> [workspace]
> members = ["crates/*", "tools/kept"]
> exclude = ["crates/skip", "tools"]
> resolver = "3"
> TOML
```

```scrut
$ cat > ws/gens.ncl <<'NCL'
> let probe = import probe in
> { registries.probe.path = "../probe" }
> & probe.layout
> NCL
```

```scrut
$ gens -C ws sync > /dev/null && jq -r '.members[]' ws/members.json
crates/alpha/Cargo.toml
libs/shared/Cargo.toml
tools/kept/Cargo.toml
```

```scrut
$ jq -r '.binaries[]' ws/members.json
tools/kept/Cargo.toml
```

The walk stays out of nested repositories, as git does: a clone under `crates/` is not the
project's, though `crates/*` matches it.

```scrut
$ mkdir -p ws/crates/clone && git -C ws/crates/clone init -q && cp ws/crates/alpha/Cargo.toml ws/crates/clone/
```

A submodule the project's `.gitmodules` declares is the project's, and its manifests count.

```scrut
$ git -C ws init -q && mkdir sub && git -C sub init -q && cp ws/libs/shared/Cargo.toml sub/ && git -C sub add Cargo.toml && git -C sub commit -qm sub
```

```scrut
$ git -C ws -c protocol.file.allow=always submodule add -q "$PWD/sub" crates/sub
```

```scrut
$ gens -C ws sync > /dev/null && jq -r '.members[]' ws/members.json
crates/alpha/Cargo.toml
libs/shared/Cargo.toml
tools/kept/Cargo.toml
crates/sub/Cargo.toml
```

`gens.paths` lists a binary's sources without reading them, so a `src/main.rs` that is not text
still makes `crates/alpha` build a binary.

```scrut
$ printf '\377' > ws/crates/alpha/src/main.rs && gens -C ws sync > /dev/null && jq -r '.binaries[]' ws/members.json
tools/kept/Cargo.toml
crates/alpha/Cargo.toml
```
