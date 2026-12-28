---
shell: tests/scrut/fixture
---

# Settings nothing reads

A record in `gens.ncl` is open, so a package that renames its data leaves a project's old path
behind without anything reading it. gens refuses a top-level field that no package declares, gens
does not read, and `gens.ncl` does not read itself.

The registry's rust package declares its lints under `cargo`, beside the open records of an hk, a
CI and a mise package.

```scrut
$ load loqui
```

## A setting at a path the package renamed

```scrut
$ load app
```

```scrut
$ gens -C app sync 2>&1
error: gens.ncl sets values nothing reads:
  rust.lints.clippy.todo, set in gens.ncl:4: no package declares rust; did you mean cargo.lints.clippy.todo?
[1]
```

```scrut
$ gens -C app sync --check 2>&1
error: gens.ncl sets values nothing reads:
  rust.lints.clippy.todo, set in gens.ncl:4: no package declares rust; did you mean cargo.lints.clippy.todo?
[1]
```

```scrut
$ ls -A app
gens.ncl
```

## A typo in a top-level name

A typo at a value a package leaves to the project shows as the typo, not as the value left out.
Each value has its line, and one that no package has a place for has no suggestion.

```scrut
$ load app.misspelled
```

```scrut
$ gens -C app sync 2>&1
error: gens.ncl sets values nothing reads:
  licence.spdx, set in gens.ncl:5: no package declares licence; did you mean license.spdx?
  crago.lints.clippy.todo, set in gens.ncl:7: no package declares crago; did you mean cargo.lints.clippy.todo?
  crago.lints.clippy.unwrap_used, set in gens.ncl:8: no package declares crago; did you mean cargo.lints.clippy.unwrap_used?
  verbose, set in gens.ncl:10: no package declares verbose
[1]
```

`gens init` fails on one it would write, and leaves `gens.ncl` as it was.

```scrut
$ mkdir fresh && gens -C fresh init --path ../loqui rust --set license.spdx=MIT --set rust.lints.clippy.todo=warn 2>&1
error: gens.ncl sets values nothing reads:
  rust.lints.clippy.todo, set in gens.ncl:18: no package declares rust; did you mean cargo.lints.clippy.todo?
gens.ncl is left as it was
[1]
```

```scrut
$ ls -A fresh
```

## Open records

A project adds its own names below what a package declares, reads fields of its own, holds a
package of its own, and marks a field it keeps for something else `not_exported`.

```scrut
$ load app.spelled-right
```

```scrut
$ gens -C app sync
Cargo.toml#lints.clippy.dbg_macro: created "warn", loqui default
Cargo.toml#lints.clippy.print_stdout: created "deny", set in gens.ncl:11
Cargo.toml#lints.clippy.todo: created "deny", loqui default
*json* (glob+)
```

```scrut
$ gens -C app sync --check
```

## A registry that imports itself

Its `gens.ncl` is its manifest and its project's declaration, and a field its packages import from
there is read.

```scrut
$ load self
```

```scrut
$ gens -C self sync
fmt.json#width: created 80, self default
```

A registry that merges none of its packages still holds what they read.

```scrut
$ load self.no-self && cat self/gens.ncl
{
  name = "self",
  gens = "0.1",
  packages.fmt = "fmt",
  widths.narrow = 80,
}
```

```scrut
$ gens -C self sync
fmt.json#width: removed 80, self default
```
