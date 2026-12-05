# Facts

A package reads the project through gens's core library: `gens.files` holds the text of each file
a registry's Nickel names literally, `gens.glob` the files a literal pattern matches, and
`gens.facts` what the core library parses from them, as `gens.facts.go.module` from `go.mod`.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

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
$ gens init app --path ../golang go
gens.ncl: created
golangci.json#prefix: created ← go.module @ golang
golangci.json#timeout: created ← go.lint.timeout @ golang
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
$ gens sync app
golangci.json#prefix: replaced ← go.module @ golang, set in gens.ncl
```

A project without `go.mod` fails, saying where the module comes from.

```scrut
$ mkdir bare && gens init bare --path ../golang go 2>&1 | head -n 2
error: contract broken by a value
       go.module: the project has no go.mod declaring a module; set go.module in gens.ncl
```

`--set` gives it the module instead.

```scrut
$ gens init bare --path ../golang go --set go.module=example.com/bare
gens.ncl: created
golangci.json#prefix: created ← go.module @ golang, set in gens.ncl
golangci.json#timeout: created ← go.lint.timeout @ golang
```

## Facts inside `gens.defaults`

`gens.defaults` reads every value it marks, so a fact there would fail even where the project
overrides it; gens refuses it.

```scrut
$ sed -i.orig 's/{ lint.timeout = "5m" }/{ lint.timeout = "5m", module = gens.facts.go.module }/' golang/go/main.ncl
```

```scrut
$ gens sync bare 2>&1
error: registry golang: go/main.ncl: `gens.defaults` would read `gens.facts` even where a project overrides the value; declare it `| default` beside `gens.defaults`
[1]
```

```scrut
$ mv golang/go/main.ncl.orig golang/go/main.ncl
```

## Facts from git and the clock

`gens.facts.git.user` is git's `user.name` and `gens.facts.date.year` the current year. They
change by machine and by day, so only a file written once, under `gens.Seed`, may hold them.

```scrut
$ mkdir -p signed/license && echo '{ name = "signed", packages.license = "license" }' > signed/gens.ncl
```

```scrut
$ cat > signed/license/main.ncl <<'NCL'
> let gens = import gens in
> {
>   license = {
>     holder | String | default = gens.facts.git.user,
>     year | String | default = gens.facts.date.year,
>     outputs = { "LICENSE" | gens.Seed = "Copyright %{license.year} %{license.holder}\n" },
>   },
> }
> NCL
```

```scrut
$ git init -q owned && git -C owned config user.name "Ada Vos"
```

```scrut
$ gens init owned --path ../signed license
gens.ncl: created
LICENSE: created ← license.outputs.LICENSE @ signed
```

```scrut
$ grep -c "^Copyright $(date -u +%Y) Ada Vos$" owned/LICENSE
1
```

A value written more than once may not hold them.

```scrut
$ sed -i.orig 's|outputs = {|outputs = { "AUTHORS.json" = { holder = license.holder },|' signed/license/main.ncl
```

```scrut
$ gens sync owned 2>&1
error: AUTHORS.json#holder: gens keeps it in sync, but it reads gens.facts.git or gens.facts.date, which change by machine and by day; set what it reads in gens.ncl, or write it once with gens.Seed
[1]
```

Set in `gens.ncl`, the values are the project's. A file written once is kept in sync from then
on, so the project sets the year it reads too.

```scrut
$ echo "& { license = { holder = \"Ada Vos\", year = \"$(date -u +%Y)\" } }" >> owned/gens.ncl
```

```scrut
$ gens sync owned
AUTHORS.json#holder: created ← license.holder @ signed
```

```scrut
$ mv signed/license/main.ncl.orig signed/license/main.ncl
```

Without a `user.name`, the fact fails, saying so.

```scrut
$ mkdir anonymous && gens init anonymous --path ../signed license 2>&1 | head -n 2
error: contract broken by a value
       git.user: git has no user.name; set the value in gens.ncl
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
$ gens init tool --path ../versioned release
gens.ncl: created
release.json#version: created ← release.version @ versioned
```

```scrut
$ grep version tool/release.json
  "version": "1.4.2"
```

## Cargo's members

`gens.facts.cargo` reads a workspace's members as Cargo does, from `gens.glob."**/Cargo.toml"`:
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
$ gens sync ws > /dev/null && jq -r '.members[]' ws/members.json
crates/alpha/Cargo.toml
libs/shared/Cargo.toml
tools/kept/Cargo.toml
```

Cargo lists the same members.

```scrut
$ cargo metadata --no-deps --offline --format-version 1 --manifest-path ws/Cargo.toml | jq -r '.packages[].manifest_path' | sed "s#^$(cd ws && pwd -P)/##" | sort
crates/alpha/Cargo.toml
libs/shared/Cargo.toml
tools/kept/Cargo.toml
```

```scrut
$ jq -r '.binaries[]' ws/members.json
tools/kept/Cargo.toml
```

Cargo builds a binary from the same member.

```scrut
$ cargo metadata --no-deps --offline --format-version 1 --manifest-path ws/Cargo.toml | jq -r '.packages[] | select(any(.targets[]; .kind == ["bin"])) | .manifest_path' | sed "s#^$(cd ws && pwd -P)/##"
tools/kept/Cargo.toml
```
