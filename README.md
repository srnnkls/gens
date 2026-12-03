# gens

*gēns • a clan*

> Latin *gēns* ("clan, house"): a Roman family whose members share an ancestor and a name,
> and each keeps a first name of their own. From Proto-Indo-European *ǵenh₁- ("to beget").
>
> Pronunciation: /ɡẽːs/ (Classical), /d͡ʒens/ (Ecclesiastical)

## About

gens keeps a project's setup aligned with a shared registry of packages. A project declares its
setup in `gens.ncl`, a Nickel file that merges packages from a registry and customizes them, and
`gens sync` writes what those packages declare into the project's files: lint tables into
`Cargo.toml`, a `rustfmt.toml`, a toolchain pin, a `deny.toml`.

The files stay the user's. gens edits them in place through
[meros](https://github.com/srnnkls/meros) and leaves alone every key and comment it did not
write; what it did write goes into a record, `.gens/state.json`, committed with the files. A
managed value the user has since changed comes back as a conflict and is never overwritten.
Values a package drops get removed. Ask about any value and gens names the package part that set
it, or the override in `gens.ncl`.

Reach for it when several projects follow one set of conventions and each still needs its own
exceptions — the case where copied config drifts and regenerated config eats local edits.

## Installation

gens builds from source with Rust 1.96 or newer. It takes meros by path, so clone meros next to
the gens checkout first:

```sh
git clone https://github.com/srnnkls/meros ../meros
cargo install --path .
```

## Getting started

A registry is a directory of named registries; this repository ships one, `registry/loqui`, with
a `rust` package. Point a project at it with a `gens.ncl`:

```nickel
let loqui = import "loqui/gens.ncl" in
loqui.rust & {
  rust.lints.clippy.todo | force = "warn",
}
```

Then sync, passing the registry directory:

```console
$ gens sync . --registry ~/src/gens/registry
Cargo.toml#lints.clippy.allow_attributes: created ← rust/lints
Cargo.toml#lints.clippy.dbg_macro: created ← rust/lints
…
Cargo.toml#lints.clippy.todo: created ← rust/lints, set in gens.ncl
…
```

Each line is one value, addressed as `FILE#UNIT`, with what happened to it and where it came
from. `--check` makes the same comparison without writing and exits 1 if anything would change,
which is the form for CI. `explain` reads the record:

```console
$ gens explain . 'Cargo.toml#lints.clippy.todo'
Cargo.toml#lints.clippy.todo ← rust/lints, set in gens.ncl (as written)
```

Edit a managed value by hand and the next sync stops on it:

```console
$ gens sync . --registry ~/src/gens/registry
rustfmt.toml#max_width: conflict, edited since written ← rust/format
```

Resolve it by restoring the value, or by moving the change into `gens.ncl`. `--adopt` takes
values already present where a package declares them, for a project that had its setup before
gens.

## Customizing

A package keeps its data under its own name, so `gens.ncl` customizes it at the same path:

- a plain field adds a value: `rust.lints.clippy.print_stdout = "deny"`;
- `| force` replaces one: `rust.lints.clippy.todo | force = "warn"`;
- a plain field that differs from the package's value fails, naming both lines;
- options switch whole layouts: `rust.options.lints = 'package` puts the lint table in every
  member's `[lints]` instead of `[workspace.lints]`.

A value marked `core.Seed` in the package, like the toolchain channel, is written once and then
belongs to the project, so a bump in `rust-toolchain.toml` stays. Overriding it in `gens.ncl`
puts it back under management.

Two packages writing the same value is an error, and the sync names both.

## Writing packages

A registry's `gens.ncl` names its packages; each package's `gens.ncl` declares its data,
the project files it reads (`inputs`) and the `values` it places into them. Plain data stays in
its own format — the rust package imports `lints.toml`, `rustfmt.toml` and `deny.toml` as they
are. The standard library in [`nickel/std`](nickel/std) selects Cargo members and places
values; [`nickel/README.md`](nickel/README.md) covers it and the naming rules packages follow.

## Development

```sh
cargo test
mise run test-scrut
```

`test-scrut` runs the [scrut](https://github.com/facebookincubator/scrut) suite in
[`tests/scrut`](tests/scrut): one project walking from a single crate to a workspace, with every
command's output on the page.
