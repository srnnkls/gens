# core

gens's core library, which every package imports as `import gens`: `place`, which puts an
output's files into the project, the layouts of files whose place depends on the project
(`layouts/`), what packages read of the project (`files`, `glob`, `paths`, and `facts` parsed
from them in `facts.ncl` and `facts/`), `host`, what `gens init` reads of the host, `min_version`,
the oldest gens the project and its registries allow, the markers gens reads
(`freeze`, `refuse`, `alone`, `Keyed`, `Seed`, `Init`), and `defaults`, which declares a record of data as
defaults. gens is built with this directory and writes it into its store; every gens reads its
own. The packages themselves live in registries
(`../registry/loqui/`): a registry's `gens.ncl` names them, and each package's `main.ncl`
declares data and `outputs`, per file what goes into it.

A layout, keyed by the file it owns, places what a package writes there with `place`, a function
of one value from `outputs` that reads the project through `facts`, as the `Cargo.toml` layout reads
`facts.cargo`'s workspace and members. gens applies it to each value on its own, so every unit
keeps its lineage: the expression the value was written as (`rust.lints`) and the path inside it.
What depends on what gens wrote stays a mark gens decides at sync time: `alone` refuses a member's
`lints.workspace` while its `[lints]` holds lints gens did not write.

A package declares every value `| default`, and gens refuses a registry's package value at any
other priority, so a project's `gens.ncl` customizes a package with plain fields: one replaces a
value, a new one extends a table. `outputs` and `requires` only route values and are left out.

```nickel
let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& {
  layouts."Cargo.toml".lints = 'package,
  cargo.lints.clippy.todo = "warn",
  cargo.lints.clippy.print_stdout = "deny",
}
```

Fixed data stays a plain file, declared through `gens.defaults`, which makes each value in a record
a default: `lints = gens.defaults (import "lints.toml")`. Nickel puts a priority on one field,
never on the fields under it, so a `| default` on a record would let any override replace it
whole. `gens.defaults` rebuilds the fields and drops their other annotations, so a marked field
goes beside it, `toolchain.channel | gens.Seed | default = "1.100.1"`; gens refuses one inside.

## Compatibility

Within a major release, the core library only adds: a field, a layout, a marker or a fact. A
newer gens then writes the files of a project an older one synced byte for byte as it did. A
change to what existing declarations write, as a layout placing a value elsewhere, waits for the
next major release or comes as a new opt-in a project sets.

## Naming

A Nickel record's fields see each other, so `let edition = "2024" in { edition = edition }`
refers to itself and fails. Names are chosen so that this cannot happen:

1. Names are used qualified: imported packages (`gens.freeze`, `gens.place`) and a
   package's own data, which lives in the package's namespace (`rust.lints`), the same path a
   project overrides. A qualified name cannot be mistaken for a field.
2. Inside the namespace, fields may build on their siblings; outside, nothing is destructured.
3. Functions take verb or relation names (`place`, `freeze`), parameters take role
   nouns (`files`, `path`). Records with arbitrary keys are built through `std`, not by hand.
4. `outputs` keeps the file level apart from paths inside the file: a file path is its own
   field, `"Cargo.toml" = { lints = … }`, never folded into a dotted path like
   `"Cargo.toml".lints`.
