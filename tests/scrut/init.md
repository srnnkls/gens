---
shell: tests/scrut/fixture
---

# gens init

`gens init` writes a project's `gens.ncl`, declaring one registry by the name its manifest gives
it and merging packages from it, then syncs. Run again, it appends more packages.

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
$ gens -C "$project" init --path "$PWD/tools" format
gens.ncl: created
rustfmt.toml#max_width: created 90, tools default
```

```scrut
$ cat "$project/gens.ncl"
let tools = import tools in
{
  gens = "*", (glob)
  registries = {
    tools = {
      path = "*/tools", (glob)
    },
  },
}
& tools.format
```

`gens` names the oldest gens the project allows: the one that wrote it.

```scrut
$ grep -c "^  gens = \"$version\",$" "$project/gens.ncl"
1
```

The same init again changes nothing.

```scrut
$ gens -C "$project" init --path "$PWD/tools" tools.format
```

## More packages

A package `gens.ncl` does not merge yet is appended; the registry needs no flags again.

```scrut
$ gens -C "$project" init tools.taplo
gens.ncl: replaced
taplo.toml#formatting.indent_string: created "  ", tools default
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
$ gens -C "$project" init tools.missing 2>&1 | tail -n 1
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
$ gens -C "$project" init --path ../elsewhere taplo 2>&1
error: gens.ncl declares registry tools differently; change it there
[1]
```

```scrut
$ gens -C "$project" init loqui.rust 2>&1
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
$ gens -C fetched init --git "$PWD/loqui-git" --branch main rust | awk '{ sub(/[#:].*/, "", $1); print $1, $2 }' | sort | uniq -c | sed 's/^ *//'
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
  gens = "*", (glob)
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
1
```

`--version` declares the versions to take the newest tag of, for `init` alone; elsewhere it prints
gens's own.

```scrut
$ git -C loqui-git tag v0.3.0 && mkdir ranged && gens -C ranged init --git "$PWD/loqui-git" --version 0.3 rust | tail -n 1
rustfmt.toml#use_try_shorthand: created true, loqui default
```

```scrut
$ grep -E 'git|version = "0.3' ranged/gens.ncl && grep -E 'version|tag' ranged/gens.lock
      git = "*/loqui-git", (glob)
      version = "0.3",
      version = "0.3",
      tag = "v0.3.0",
```

```scrut
$ gens --version
gens * (glob)
```

```scrut
$ mkdir twice && gens -C twice init --git "$PWD/loqui-git" --version 0.3 --tag v0.3.0 rust 2>&1 | head -n 1
error: the argument '--version <RANGE>' cannot be used with '--tag <TAG>'
```

A pinned registry is called what its pinned commit calls it, though the branch renames it since:

```scrut
$ mkdir moving pinned && cp -R "$registry/loqui" moving/loqui && git -C moving/loqui init -q -b main && git -C moving/loqui add gens.ncl packages && git -C moving/loqui commit -qm loqui
```

```scrut
$ gens -C pinned init --git "$PWD/moving/loqui" rust | tail -n 1
rustfmt.toml#use_try_shorthand: created true, loqui default
```

```scrut
$ perl -pi -e 's/name = "loqui"/name = "lingua"/' moving/loqui/gens.ncl && git -C moving/loqui commit -qm lingua gens.ncl
```

```scrut
$ gens -C pinned init --git "$PWD/moving/loqui" rust && grep -c lingua pinned/gens.ncl
0
[1]
```

```scrut
$ mkdir renamed && gens -C renamed init --git "$PWD/moving/loqui" rust | tail -n 1
rustfmt.toml#use_try_shorthand: created true, lingua default
```

## Declaring the registry

A project without `gens.ncl` needs its registry declared.

```scrut
$ mkdir bare && gens -C bare init loqui.rust 2>&1
error: the project holds no gens.ncl yet; declare its registry with --git or --path
[1]
```

A bare package needs a registry to belong to.

```scrut
$ gens -C bare init rust 2>&1
error: rust: name its registry, as `loqui.rust`, or declare one with --git or --path
[1]
```

A forge's short form needs a forge gens knows.

```scrut
$ gens -C bare init --git gitea:srnnkls/loqui rust 2>&1
error: `gitea:srnnkls/loqui` is neither a URL nor a forge's short form, as `github:owner/repo`; the forges are `bitbucket:`, `codeberg:`, `github:`, `gitlab:`, `sr.ht:`
[1]
```

A `--rev` is a commit's full id.

```scrut
$ gens -C bare init --git "$PWD/loqui-git" --rev main rust 2>&1
error: `main` is not a commit id, 40 or 64 hex digits
[1]
```

A registry whose manifest gives no name is refused.

```scrut
$ mkdir nameless && echo '{ format = {} }' > nameless/main.ncl
```

```scrut
$ gens -C bare init --path ../nameless format 2>&1
error: */bare/../nameless: the registry names itself in gens.ncl, as `name = "loqui"` (glob)
[1]
```

## An existing project

`--keep` resolves each conflict toward the file, keeping what a project already holds where a
package declares other values: each value, or file written whole, becomes an override in
`gens.ncl` at the path its package defines it at, and gens records it as its own.

```scrut
$ mkdir -p styled/style && echo '{ name = "styled", packages.style = "style" }' > styled/gens.ncl
```

```scrut
$ cat > styled/style/main.ncl <<'NCL'
> {
>   rustfmt = {
>     width | default = 90,
>     tabs | default = false,
>     notes | default = "Formatted by gens.\n",
>     outputs = {
>       "rustfmt.toml" = { max_width = rustfmt.width, hard_tabs = rustfmt.tabs },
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
$ gens -C existing init --path ../styled style --keep
gens.ncl: created
NOTES.md: kept in gens.ncl as rustfmt.notes
rustfmt.toml#hard_tabs: kept in gens.ncl as rustfmt.tabs
rustfmt.toml#max_width: kept in gens.ncl as rustfmt.width
```

```scrut
$ tail -n 8 existing/gens.ncl
& styled.style
& {
  rustfmt = {
    notes = "mine\n",
    tabs = true,
    width = 100,
  },
}
```

A `.jsonc` file's comments and trailing commas do not keep its values from being kept.

```scrut
$ mkdir -p tidy/editor noted && echo '{ name = "tidy", packages.editor = "editor" }' > tidy/gens.ncl
```

```scrut
$ echo '{ editor = { ruler | default = 80, outputs = { "settings.jsonc" = { ruler = editor.ruler } } } }' > tidy/editor/main.ncl
```

```scrut
$ printf '{\n  // as the team agreed\n  "ruler": 100,\n}\n' > noted/settings.jsonc
```

```scrut
$ gens -C noted init --path ../tidy editor --keep
gens.ncl: created
settings.jsonc#ruler: kept in gens.ncl as editor.ruler
```

```scrut
$ tail -n 5 noted/gens.ncl && cat noted/settings.jsonc
& {
  editor = {
    ruler = 100,
  },
}
{
  // as the team agreed
  "ruler": 100,
}
```

Any other flag leaves `gens.ncl` without an override.

```scrut
$ for settle in adopt merge replace; do mkdir "$settle" && echo '{ "ruler": 100 }' > "$settle/settings.jsonc" && gens -C "$settle" init --path ../tidy editor "--$settle" 2>&1; tail -n 1 "$settle/gens.ncl"; done
gens.ncl: created
settings.jsonc#ruler: conflict, 100 set outside gens; gens would write 80, tidy default; --keep keeps it, --replace replaces it
& tidy.editor
gens.ncl: created
settings.jsonc#ruler: conflict, 100 set outside gens; gens would write 80, tidy default; --keep keeps it, --replace replaces it
& tidy.editor
gens.ncl: created
settings.jsonc#ruler: 100 → 80, tidy default
& tidy.editor
```

A `gens.ncl` that is a link stays one, and keeps the permissions of the file it names.

```scrut
$ mkdir linked shared && cp noted/gens.ncl shared && chmod 600 shared/gens.ncl && ln -s ../shared/gens.ncl linked
```

```scrut
$ gens -C linked init --set editor.ruler:=90 --refresh editor.ruler
gens.ncl: replaced
settings.jsonc#ruler: created 90, set in gens.ncl:17
```

```scrut
$ readlink linked/gens.ncl && ls -l shared/gens.ncl | cut -c 1-10 && tail -n 5 shared/gens.ncl
../shared/gens.ncl
-rw-------
& {
  editor = {
    ruler = 90,
  },
}
```

One that leads to no file yet still leads there when the sync fails, and the file is gone again.

```scrut
$ mkdir leading && ln -s ../led.ncl leading/gens.ncl
```

```scrut
$ gens -C leading init --path ../tidy missing 2>&1 | tail -n 1
gens.ncl is left as it was
```

```scrut
$ readlink leading/gens.ncl && test ! -e led.ncl && echo gone
../led.ncl
gone
```

A `gens.ncl` that cannot be written is named.

```scrut
$ mkdir closed && cp noted/* closed && chmod 555 closed
```

```scrut
$ gens -C closed init --set editor.ruler:=90 --refresh editor.ruler 2>&1; chmod 755 closed
error: gens.ncl: Permission denied (os error 13)
```

```scrut
$ cmp noted/gens.ncl closed/gens.ncl && echo unchanged
unchanged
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
$ gens -C own sync
rustfmt.toml#max_width: created 80, set through the package, from values the project sets
```

```scrut
$ cat own/rustfmt.toml
max_width = 80
```

An entry the project does not merge stays out of what the registry writes, even when the project
declares every package it adds to.

```scrut
$ mkdir -p apart/format apart/tabs
```

```scrut
$ cat > apart/format/main.ncl <<'NCL'
> { fmt = { options = { width | default = 90 }, outputs = { "fmt.json" = std.serialize 'Json fmt.options } } }
> NCL
```

```scrut
$ echo '{ fmt.options.tabs | default = true }' > apart/tabs/main.ncl
```

```scrut
$ printf 'let apart = import apart in\n{ name = "apart", gens = "0.1", packages = { format = "format", tabs = "tabs" } }\n& apart.format\n' > apart/gens.ncl && gens -C apart sync
fmt.json: created, apart default
```

## A value the project must set

A package declares a value without a default by its contract alone, and describes it with
`doc`; leaving it out fails, listing each such value with its description.

```scrut
$ mkdir -p need/go module && echo '{ name = "need", packages.go = "go" }' > need/gens.ncl
```

```scrut
$ cat > need/go/main.ncl <<'NCL'
> {
>   go = {
>     module | String | doc "The Go module path, as example.com/app",
>     outputs = { "golangci.json" = { prefix = go.module } },
>   },
> }
> NCL
```

```scrut
$ gens -C module init --path ../need go 2>&1 | head -n 2
error: gens.ncl leaves values to set:
  go.module: The Go module path, as example.com/app; set it in gens.ncl, or with `gens init --set go.module=…`
```

`--set` writes the value into `gens.ncl`. A value the package leaves to the project is its input,
not an override, so lineage names the package.

```scrut
$ gens -C module init --path ../need go --set go.module=example.com/x
gens.ncl: created
golangci.json#prefix: created "example.com/x", set in gens.ncl:13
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
$ mkdir licensed && gens -C licensed init --path ../legal license --set license.id=MIT --set license.holder="Ada Vos"
gens.ncl: created
LICENSE: created, legal default
```

```scrut
$ cat licensed/LICENSE
MIT License, Ada Vos
```

## A file every package adds to

Packages add to a record another package renders into one file: here each language turns on its
layer of `hooks.txt`, which the `common` package writes from the merged record.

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
$ mkdir polyglot && gens -C polyglot init --path ../layered common rust python
gens.ncl: created
hooks.txt: created, layered default
```

```scrut
$ cat polyglot/hooks.txt
python
rust
```

## Values from the host

A value marked `gens.Init` defaults to what `gens init` reads of the host through `gens.host`: git's
`user.name` and `user.email`, and the date. Init writes what the default evaluates to into
`gens.ncl`, as `--set` would, so a sync never reads the host. The value is the package's input:
lineage credits the registry, and a seeded file stays seeded.

```scrut
$ mkdir -p signed/license && echo '{ name = "signed", packages.license = "license" }' > signed/gens.ncl
```

```scrut
$ cat > signed/license/main.ncl <<'NCL'
> let gens = import gens in
> {
>   license = {
>     holder | String | gens.Init | default = gens.host.git.user,
>     year | String | gens.Init | default = gens.host.date.year,
>     outputs = { "LICENSE" | gens.Seed = "Copyright %{license.year} %{license.holder}\n" },
>   },
> }
> NCL
```

```scrut
$ git init -q owned && git -C owned config user.name "Ada Vos"
```

```scrut
$ SOURCE_DATE_EPOCH=1767225600 gens -C owned init --path ../signed license
gens.ncl: created
license.holder = "Ada Vos": set in gens.ncl from gens.host.git.user
license.year = "2026": set in gens.ncl from gens.host.date.year
LICENSE: created, signed default
```

```scrut
$ tail -n 6 owned/gens.ncl
& {
  license = {
    holder = "Ada Vos",
    year = "2026",
  },
}
```

```scrut
$ cat owned/LICENSE
Copyright 2026 Ada Vos
```

Edited in `gens.ncl`, the value is still the package's input, and the seeded file, still as gens
wrote it, follows.

```scrut
$ sed -i.orig 's/"Ada Vos"/"Ada Vos and others"/' owned/gens.ncl && gens -C owned sync --check
LICENSE: replaced, signed default
[1]
```

A `gens.ncl` leaving the value out fails the sync, which never reads the host; `gens init` with
no package fills it.

```scrut
$ mv owned/gens.ncl.orig owned/gens.ncl && head -n 10 owned/gens.ncl > owned/hand.ncl && mv owned/hand.ncl owned/gens.ncl
```

```scrut
$ gens -C owned sync 2>&1
error: gens.ncl leaves values to set:
  license.holder: `gens init` fills it with gens.host.git.user
  license.year: `gens init` fills it with gens.host.date.year
[1]
```

```scrut
$ SOURCE_DATE_EPOCH=1767225600 gens -C owned init
gens.ncl: replaced
license.holder = "Ada Vos": set in gens.ncl from gens.host.git.user
license.year = "2026": set in gens.ncl from gens.host.date.year
```

Without a `user.name`, init fails, naming the value.

```scrut
$ mkdir anonymous && GIT_CONFIG_GLOBAL=/dev/null gens -C anonymous init --path ../signed license 2>&1 | head -n 3
error: license.holder: gens init cannot fill it; set it in gens.ncl, or with `gens init --set license.holder=…`
contract broken by a value
       git has no user.name; add it with `git config user.name <value>`
```

`gens.host.git.email` is git's `user.email`:

```scrut
$ mkdir -p mailed/contact && echo '{ name = "mailed", packages.contact = "contact" }' > mailed/gens.ncl && cat > mailed/contact/main.ncl <<'NCL'
> let gens = import gens in
> { contact = { mail | String | gens.Init | default = gens.host.git.email, outputs."contact.json".mail = contact.mail } }
> NCL
```

```scrut
$ git init -q reached && git -C reached config user.email ada@example.invalid && gens -C reached init --path ../mailed contact
gens.ncl: created
contact.mail = "ada@example.invalid": set in gens.ncl from gens.host.git.email
contact.json#mail: created "ada@example.invalid", set in gens.ncl:13
```

Read anywhere but in a value marked `gens.Init`, `gens.host` fails on every machine.

```scrut
$ echo '& { license.outputs."AUTHORS" = (import gens).host.git.user }' >> owned/gens.ncl
```

```scrut
$ gens -C owned sync 2>&1 | head -n 2
error: contract broken by a value
       gens.host is read by gens init only, through a value marked gens.Init
```

`--set` takes a value from the environment by its name, failing when it is not set; the
environment is the person running gens's, never a registry's.

```scrut
$ mkdir named && FULL_NAME="Bo Lin" SOURCE_DATE_EPOCH=1767225600 gens -C named init --path ../signed license --set license.holder=@env:FULL_NAME | head -n 2
gens.ncl: created
license.year = "2026": set in gens.ncl from gens.host.date.year
```

```scrut
$ cat named/LICENSE
Copyright 2026 Bo Lin
```

Values `--set` gives and values init fills go into one record.

```scrut
$ tail -n 6 named/gens.ncl
& {
  license = {
    holder = "Bo Lin",
    year = "2026",
  },
}
```

```scrut
$ mkdir unnamed && gens -C unnamed init --path ../signed license --set license.holder=@env:NO_SUCH_NAME 2>&1
error: --set license.holder=@env:NO_SUCH_NAME: NO_SUCH_NAME is not set
[1]
```

`gens.host.git.repository` is the https URL origin's remote names, whatever form the remote takes;
credentials in the remote's URL never reach Nickel.

```scrut
$ mkdir -p hosted/crate && echo '{ name = "hosted", packages.crate = "crate" }' > hosted/gens.ncl
```

```scrut
$ cat > hosted/crate/main.ncl <<'NCL'
> let gens = import gens in
> {
>   crate = {
>     repository | String | gens.Init | default = gens.host.git.repository,
>     outputs = { "repo.json" = { url = crate.repository } },
>   },
> }
> NCL
```

```scrut
$ git init -q cloned && git -C cloned remote add origin git@github.com:ada/cloned.git
```

```scrut
$ gens -C cloned init --path ../hosted crate | head -n 2
gens.ncl: created
crate.repository = "https://github.com/ada/cloned": set in gens.ncl from gens.host.git.repository
```

```scrut
$ git -C cloned remote set-url origin https://bot:secret@gitlab.com/ada/cloned.git/ && sed -i.orig '/repository = /d' cloned/gens.ncl && gens -C cloned init | grep "^crate.repository"
crate.repository = "https://gitlab.com/ada/cloned": set in gens.ncl from gens.host.git.repository
```

A repository without a remote leaves the value unfilled; init fails, saying how to give it one.

```scrut
$ git init -q unhosted && gens -C unhosted init --path ../hosted crate 2>&1 | head -n 3
error: crate.repository: gens init cannot fill it; set it in gens.ncl, or with `gens init --set crate.repository=…`
contract broken by a value
       git has no remote.origin.url; add it with `git remote add origin <url>`
```

A value marked `| optional` beside `gens.Init` may stay absent: init warns, leaves it out of
`gens.ncl` and of every output, and writes the rest.

```scrut
$ mkdir -p linked/kit && echo '{ name = "linked", packages.kit = "kit" }' > linked/gens.ncl
```

```scrut
$ cat > linked/kit/main.ncl <<'NCL'
> let gens = import gens in
> {
>   kit = {
>     package = {
>       name | String | default = "kit",
>       repository | String | optional | gens.Init | default = gens.host.git.repository,
>     },
>     outputs = { "kit.json" = { package = kit.package } },
>   },
> }
> NCL
```

```scrut
$ gens -C unhosted init --path ../linked kit 2> warning.txt && cat warning.txt
gens.ncl: created
kit.json#package.name: created "kit", linked default
warning: kit.package.repository: gens init leaves it out: git has no remote.origin.url; add it with `git remote add origin <url>`; set it in gens.ncl, or with `gens init --set kit.package.repository=…`
```

```scrut
$ jq -c . unhosted/kit.json && gens -C unhosted sync --check
{"package":{"name":"kit"}}
```

```scrut
$ gens -C unhosted trace kit.json | grep -c repository
0
[1]
```

A value reading it fails, naming it.

```scrut
$ echo '& { kit.outputs."url.json".url = kit.package.repository }' >> unhosted/gens.ncl && gens -C unhosted sync 2>&1 | head -n 2
error: contract broken by a value
       kit.package.repository is absent: gens.ncl leaves it out, and only gens init reads gens.host.git.repository; set it in gens.ncl, or with `gens init --set kit.package.repository=…`
```

`--refresh` fills a value again from the host, replacing what `gens.ncl` holds, and a seeded file
still as gens wrote it follows.

```scrut
$ SOURCE_DATE_EPOCH=1798761600 gens -C named init --refresh license.year
gens.ncl: replaced
license.year = "2027": set in gens.ncl from gens.host.date.year
LICENSE: replaced, signed default
```

```scrut
$ grep year named/gens.ncl
    year = "2027",
```

```scrut
$ cat named/LICENSE
Copyright 2027 Bo Lin
```

```scrut
$ gens -C named init --refresh license.id 2>&1
error: --refresh license.id: gens.ncl sets no license.id
[1]
```

A filled value is written as Nickel, so an enum variant keeps its tag and its data.

```scrut
$ mkdir -p chosen/terms && echo '{ name = "chosen", packages.terms = "terms" }' > chosen/gens.ncl
```

```scrut
$ cat > chosen/terms/main.ncl <<'NCL'
> let gens = import gens in
> let Signed = { holder | String, year | String } in
> {
>   terms = {
>     license
>       | [| 'Mit Signed, 'MitOrApache2 Signed |]
>       | gens.Init
>       | default = 'MitOrApache2 { holder = gens.host.git.user, year = gens.host.date.year },
>     notice | [| 'Short, 'Long |] | gens.Init | default = 'Short,
>     outputs = {
>       "LICENSE" | gens.Seed =
>         terms.license
>         |> match {
>           'Mit signed => "MIT, %{signed.year} %{signed.holder}\n",
>           'MitOrApache2 signed => "MIT OR Apache-2.0, %{signed.year} %{signed.holder}\n",
>         },
>     },
>   },
> }
> NCL
```

```scrut
$ git init -q dual && git -C dual config user.name "Kim Oyelaran"
```

```scrut
$ SOURCE_DATE_EPOCH=1767225600 gens -C dual init --path ../chosen terms
gens.ncl: created
terms.license = 'MitOrApache2 { holder = "Kim Oyelaran", year = "2026" }: set in gens.ncl from 'MitOrApache2 { holder = gens.host.git.user, year = gens.host.date.year }
terms.notice = 'Short: set in gens.ncl from 'Short
LICENSE: created, chosen default
```

```scrut
$ tail -n 9 dual/gens.ncl
& {
  terms = {
    license = 'MitOrApache2 {
      holder = "Kim Oyelaran",
      year = "2026",
    },
    notice = 'Short,
  },
}
```

```scrut
$ cat dual/LICENSE && gens -C dual sync --check
MIT OR Apache-2.0, 2026 Kim Oyelaran
```

A field whose name has a dot in it is filled as the one field it is.

```scrut
$ mkdir -p dotted/hosts && echo '{ name = "dotted", packages.hosts = "hosts" }' > dotted/gens.ncl
```

```scrut
$ cat > dotted/hosts/main.ncl <<'NCL'
> let gens = import gens in
> {
>   hosts = {
>     "example.com" | String | gens.Init | default = gens.host.date.year,
>     outputs = { "hosts.json" = { since = hosts."example.com" } },
>   },
> }
> NCL
```

```scrut
$ mkdir hosting && SOURCE_DATE_EPOCH=1767225600 gens -C hosting init --path ../dotted hosts | head -n 2
gens.ncl: created
hosts.example.com = "2026": set in gens.ncl from gens.host.date.year
```

```scrut
$ tail -n 5 hosting/gens.ncl && cat hosting/hosts.json
& {
  hosts = {
    "example.com" = "2026",
  },
}
{
  "since": "2026"
}
```

A value of any other kind is written as Nickel reads it, a number in full.

```scrut
$ mkdir -p kinds/limits && echo '{ name = "kinds", packages.limits = "limits" }' > kinds/gens.ncl
```

```scrut
$ cat > kinds/limits/main.ncl <<'NCL'
> let gens = import gens in
> {
>   limits = {
>     values | gens.Init | default = {
>       least = -3,
>       most = 18446744073709551615,
>       more = 1e21,
>       rates = [1.5, 1 / 3, 2.0, -0.0],
>       "no one" = null,
>       strict = true,
>       around = [[], {}],
>     },
>     outputs."limits.json" = { strict = limits.values.strict },
>   },
> }
> NCL
```

```scrut
$ mkdir limited && gens -C limited init --path ../kinds limits | sed 's/: set in .*//'
gens.ncl: created
limits.values = { around = [ [], {} ], least = -3, more = 1000000000000000000000, most = 18446744073709551615, "no one" = null, rates = [ 1.5, 0.3333333333333333, 2, 0 ], strict = true }
limits.json#strict: created true, set in gens.ncl:28
```

`--refresh` fills a value named twice, or inside another one named, once.

```scrut
$ gens -C limited init --refresh limits.values.strict --refresh limits.values --refresh limits.values | head -n 1
gens.ncl: replaced
```

```scrut
$ grep -c 'values = {' limited/gens.ncl && gens -C limited sync --check
1
```

A number beyond the range of a float is refused, also inside a list or a record, and `gens.ncl`
stays as it is. An optional value is left out.

```scrut
$ mkdir -p beyond/most beyond/rates beyond/spare && echo '{ name = "beyond", packages = { most = "most", rates = "rates", spare = "spare" } }' > beyond/gens.ncl
```

```scrut
$ cat > beyond/most/main.ncl <<'NCL'
> let gens = import gens in
> { most = { value | Number | gens.Init | default = 1e400, outputs."most.json" = { value = most.value } } }
> NCL
```

```scrut
$ cat > beyond/rates/main.ncl <<'NCL'
> let gens = import gens in
> { rates = { values | gens.Init | default = { least = 1, each = [2, -1e400] }, outputs."rates.json" = rates.values } }
> NCL
```

```scrut
$ cat > beyond/spare/main.ncl <<'NCL'
> let gens = import gens in
> { spare = { value | Number | optional | gens.Init | default = 1e400, name | default = "spare", outputs."spare.json" = { name = spare.name } } }
> NCL
```

```scrut
$ mkdir over && gens -C over init --path ../beyond most 2>&1; ls over
error: most.value: gens init cannot fill it; set it in gens.ncl, or with `gens init --set most.value=…`
most.value: the number lies beyond the range of a float
gens.ncl is left as it was
```

```scrut
$ printf 'let beyond = import beyond in\n{ registries.beyond.path = "../beyond" }\n& beyond.rates\n' > over/gens.ncl && cp over/gens.ncl over.ncl && gens -C over init 2>&1; cmp over/gens.ncl over.ncl && ls over
error: rates.values: gens init cannot fill it; set it in gens.ncl, or with `gens init --set rates.values=…`
rates.values.each: the number lies beyond the range of a float
gens.ncl is left as it was
gens.ncl
```

```scrut
$ mkdir spared && gens -C spared init --path ../beyond spare 2>&1
warning: spare.value: gens init leaves it out: spare.value: the number lies beyond the range of a float; set it in gens.ncl, or with `gens init --set spare.value=…`
gens.ncl: created
spare.json#name: created "spare", beyond default
```

`PATH:=TERM` sets a value as Nickel, where `PATH=VALUE` sets a string.

```scrut
$ mkdir picked && gens -C picked init --path ../chosen terms --set "terms.license:='Mit { holder = \"Ines Bakker\", year = \"2024\" }" | head -n 1
gens.ncl: created
```

```scrut
$ grep license picked/gens.ncl && cat picked/LICENSE
    license = 'Mit { holder = "Ines Bakker", year = "2024" },
MIT, 2024 Ines Bakker
```

```scrut
$ mkdir unparsed && gens -C unparsed init --path ../chosen terms --set "terms.license:='Mit {" 2>&1 | head -n 1
error: --set terms.license: unexpected end of file when parsing --set
```

## Finding the project

Without `-C`, gens works on the nearest directory holding `gens.ncl`, from the current directory
up to the repository's root.

```scrut
$ mkdir -p named/src/deep && cd named/src/deep && gens sync --check && echo aligned
aligned
```

```scrut
$ git init -q outside && cd outside && gens sync 2>&1
error: no gens.ncl here or above, up to the repository's root; `gens init` writes one
[1]
```
