# gens nickel

The Nickel language server asks gens how a file's project resolves its imports: `gens nickel FILE`
prints the package map gens evaluates with, the files virtual imports load, and the files whose
change makes both stale. What gens generates is written to disk, so the server, and a definition
into it, reads a file.

```scrut
$ source "$TESTDIR"/_setup.sh && echo ready
ready
```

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

```scrut
$ gens nickel "$project/gens.ncl" > answer.json && jq -r '.root == env.project, .evaluate' answer.json
true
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

The virtual files the core library imports are files in the project's directory in gens's cache:

```scrut
$ jq -r '.virtual_files | keys[]' answer.json
nickelfs://gens/files.ncl
nickelfs://gens/glob.ncl
nickelfs://gens/host.ncl
```

```scrut
$ glob=$(jq -r '.virtual_files["nickelfs://gens/glob.ncl"]' answer.json) && echo "${glob#"$XDG_CACHE_HOME"/gens/projects/}" && grep -c demo "$glob"
*/virtual/gens/glob.ncl (glob)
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
$ gens nickel "$(jq -r '.packages.top_level.loqui' answer.json)/packages/rust/main.ncl"
"NotHandled"
```

```scrut
$ mkdir -p elsewhere/.git && touch elsewhere/a.ncl && gens nickel elsewhere/a.ncl
"NotHandled"
```

The language server never fetches: a registry the store lacks is an error naming a sync.

```scrut
$ mv "$XDG_CACHE_HOME/gens/sources" sources.keep && gens nickel "$project/gens.ncl" 2>&1
error: registry gens: [0-9a-f]{7} is not fetched yet; a sync fetches it (regex)
[1]
```

```scrut
$ mv sources.keep "$XDG_CACHE_HOME/gens/sources"
```
