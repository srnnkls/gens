---
shell: tests/scrut/fixture
---

# gens resolve

The Nickel language server resolves a `gens.ncl`'s imports through a package driver: `gens resolve
FILE` resolves the imports of the file's project to package roots, offline, and prints them with
the files whose change makes them stale. What gens generates is written to disk, so the server, and
a definition into it, reads a file.

A project merging a git registry, synced once, which pins and fetches it:

```scrut
$ cp -R "$registry/loqui" loqui-git && git -C loqui-git init -q -b main && git -C loqui-git add gens.ncl packages && git -C loqui-git commit -qm loqui
```

```scrut
$ printf '[package]\nname = "demo"\nversion = "0.1.0"\n' > "$project/Cargo.toml"
```

```scrut
$ cat > "$project/gens.ncl" <<NCL
> let loqui = import loqui in
> { registries.loqui.git = "$PWD/loqui-git" }
> & loqui.rust
> NCL
```

```scrut
$ gens -C "$project" sync > /dev/null && echo synced
synced
```

The sync registers gens with the language server, in the drivers directory of Nickel's data
directory: the language server runs gens, as `PATH` finds it, for every directory holding a
`gens.ncl`.

```scrut
$ driver=$(find "$HOME" -path '*nls/drivers/gens.json') && jq -r --arg gens "$(command -v gens)" '.marker, .command[1], (.command[0] == $gens)' "$driver"
gens.ncl
resolve
true
```

```scrut
$ gens resolve "$project/gens.ncl" > answer.json && jq -r 'keys[], .evaluate' answer.json
evaluate
packages
watch
false
```

`import loqui` loads loqui's checkout in the store, and loqui's own `import gens` the core
library's:

```scrut
$ loqui=$(jq -r '.packages.top_level.loqui' answer.json) && echo "${loqui#"$XDG_CACHE_HOME"/}"
gens/sources/[0-9a-f]{40} (regex)
```

```scrut
$ jq -r --arg loqui "$(jq -r '.packages.top_level.loqui' answer.json)" '.packages.packages[] | select(.parent == $loqui) | .name' answer.json
gens
```

loqui's manifest names its packages, so gens writes their index into the checkout:

```scrut
$ cat "$(jq -r '.packages.top_level.loqui' answer.json)/main.ncl"
{
  rust = import "packages/rust/main.ncl",
}
```

The core library imports the project's files, the host and the gens it needs as packages, which
gens writes into the project's directory in its cache:

```scrut
$ core=$(jq -r '.packages.top_level.gens' answer.json) && jq -r --arg core "$core" '.packages.packages[] | select(.parent == $core) | .name' answer.json
files
glob
host
min_version
paths
```

```scrut
$ glob=$(jq -r '.packages.top_level.glob' answer.json) && echo "${glob#"$XDG_CACHE_HOME"/gens/projects/}" && grep -c demo "$glob/main.ncl"
[0-9a-f]{16}/glob (regex)
1
```

The project's `gens.ncl`, its lock and the files gens reads, present or not, are watched:

```scrut
$ jq -r '.watch[]' answer.json | sed "s|^$project/||" | grep -v '^/'
.rustfmt.toml
Cargo.toml
gens.lock
gens.ncl
go.mod
rustfmt.toml
```

A file in gens's store belongs to the project that imported it, and a file under no `gens.ncl`
to the language server alone:

```scrut
$ gens resolve "$(jq -r '.packages.top_level.loqui' answer.json)/packages/rust/main.ncl"
"NotHandled"
```

```scrut
$ mkdir -p elsewhere/.git && touch elsewhere/a.ncl && gens resolve elsewhere/a.ncl
"NotHandled"
```

The language server never fetches. A project gens cannot resolve now, as one whose registries the
store lacks, answers the packages it last resolved to that remain on disk, here those gens writes
into its cache and the core library, which gens holds itself, and watches the checkouts its lock
pins, so the sync that fetches them resolves it:

```scrut
$ mv "$XDG_CACHE_HOME/gens/sources" sources.keep && gens resolve "$project/gens.ncl" 2> error.txt > missing.json; jq -r '.packages.top_level | keys[]' missing.json; grep -o 'not fetched yet' error.txt
files
gens
glob
host
min_version
paths
not fetched yet
```

```scrut
$ jq -r '.watch[]' missing.json | grep -c "^$XDG_CACHE_HOME/gens/sources/[0-9a-f]\{40\}$"
1
```

```scrut
$ rm -r "$XDG_CACHE_HOME/gens/sources" && mv sources.keep "$XDG_CACHE_HOME/gens/sources"
```

A `gens.ncl` that does not parse answers the same way, so its imports keep resolving while it is
mended:

```scrut
$ cp "$project/gens.ncl" gens.keep && echo '& {' >> "$project/gens.ncl" && gens resolve "$project/gens.ncl" 2> /dev/null | jq -r '(.packages.top_level | keys[]), (.watch | length > 0)'
files
gens
glob
host
loqui
min_version
paths
true
```

```scrut
$ mv gens.keep "$project/gens.ncl"
```

A registry file that does not parse, though nothing imports it, fails the resolution too; the
path registries `gens.ncl` declares are watched, so fixing the file asks again:

```scrut
$ cp -R "$registry/loqui" loqui-path && cp "$project/gens.ncl" gens.keep && printf '& { registries.extra.path = "%s" }\n' "$(pwd -P)/loqui-path" >> "$project/gens.ncl" && gens -C "$project" sync > /dev/null && echo synced
synced
```

```scrut
$ echo '{ x =' > loqui-path/packages/rust/scratch.ncl && gens resolve "$project/gens.ncl" 2> error.txt > broken.json; grep -c 'unexpected end of file' error.txt; jq -r --arg dir "$(pwd -P)/loqui-path" '(.watch | index($dir) != null), (.packages.top_level | has("loqui"))' broken.json
1
true
true
```

```scrut
$ mv gens.keep "$project/gens.ncl"
```

`files`, `glob`, `paths` and `host` name the packages gens writes, so no registry takes those names:

```scrut
$ cp "$project/gens.ncl" gens.keep && printf '& { registries.files.path = "%s" }\n' "$registry/loqui" >> "$project/gens.ncl" && gens -C "$project" sync 2>&1
error: gens.ncl's registry files: `files` is a package gens writes for each project; name the registry otherwise
[1]
```

```scrut
$ mv gens.keep "$project/gens.ncl"
```

A check writes nothing, the registration included:

```scrut
$ mv "$driver" driver.old && gens -C "$project" sync --check > /dev/null; test -e "$driver" || echo unregistered
unregistered
```

`gens resolve` serves the language server, and stays out of gens's help:

```scrut
$ gens --help | grep -c resolve
0
[1]
```
