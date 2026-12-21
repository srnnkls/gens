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
$ mkdir -p loqui/rust app && echo '{ name = "loqui", packages.rust = "rust" }' > loqui/gens.ncl
```

```scrut
$ cat > loqui/rust/main.ncl <<'NCL'
> let gens = import gens in
> {
>   cargo =
>     gens.defaults { lints.clippy = { todo = "deny", dbg_macro = "warn" } }
>     & { outputs."Cargo.toml" = { lints = cargo.lints } },
>   license = {
>     spdx | String,
>     private | Bool | default = false,
>     outputs."license.json" = { spdx = license.spdx },
>   },
>   hk =
>     gens.defaults { layers.rust.fast.fmt.check = "cargo fmt --check" }
>     & { outputs."hk.json" = { steps = gens.freeze (std.record.values hk.layers) } },
>   github-actions =
>     gens.defaults { setup.mise.uses = "jdx/mise-action", workflow.jobs.gate.timeout-minutes = 15 }
>     & {
>       outputs."ci.json" = {
>         jobs = github-actions.workflow.jobs,
>         setup = gens.freeze (std.record.fields github-actions.setup),
>       },
>     },
>   mise =
>     gens.defaults { tasks.test.run = "cargo test" }
>     & { outputs."mise.json" = if std.record.has_field "tasks" mise then { tasks = mise.tasks } else {} },
> }
> NCL
```

## A setting at a path the package renamed

```scrut
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & loqui.rust
> & { rust.lints.clippy.todo = "warn", license = { spdx = "MIT", private = false } }
> NCL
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
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> { registries.loqui.path = "../loqui" }
> & loqui.rust
> & {
>   licence.spdx = "MIT",
>   crago.lints.clippy = {
>     todo = "warn",
>     unwrap_used = "deny",
>   },
>   verbose = true,
> }
> NCL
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
$ cat > app/gens.ncl <<'NCL'
> let loqui = import loqui in
> {
>   name = "app",
>   gens = "0.1",
>   registries.loqui.path = "../loqui",
>   layouts."Cargo.toml".lints = 'package,
> }
> & loqui.rust
> & {
>   license.spdx = "MIT",
>   cargo.lints.clippy.print_stdout = "deny",
>   hk.layers.app.fast.check.check = check,
>   github-actions.workflow.jobs.bench.timeout-minutes = 30,
>   github-actions.setup.nix.uses = "install-nix",
>   mise.tasks.bench.run = "cargo bench",
>   check = "make check",
>   notes | not_exported = "for another tool",
>   own = { width | default = 80, outputs."own.json" = { width = own.width } },
> }
> NCL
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
$ mkdir -p self/fmt && cat > self/fmt/main.ncl <<'NCL'
> let widths = (import "../gens.ncl").widths in
> { fmt = { width | default = widths.narrow, outputs."fmt.json" = { width = fmt.width } } }
> NCL
```

```scrut
$ cat > self/gens.ncl <<'NCL'
> let self = import self in
> {
>   name = "self",
>   gens = "0.1",
>   packages.fmt = "fmt",
>   registries.self.path = ".",
>   widths.narrow = 80,
> }
> & self.fmt
> NCL
```

```scrut
$ gens -C self sync
fmt.json#width: created 80, self default
```

A registry that merges none of its packages still holds what they read.

```scrut
$ perl -ni -e 'print unless /registries.self|import self|self.fmt/' self/gens.ncl && cat self/gens.ncl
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
