# core

gens's core library, which every package imports as `import gens`: `place`, which puts an
output's files into the project, the kinds of file whose place depends on the project
(`kinds/`), and the markers gens reads (`freeze`, `refuse`, `Seed`). gens fetches it from this directory of
the gens repository at the running gens's tag. The packages themselves live in registries
(`../registry/loqui/`): a registry's `main.ncl` names them, and each package's `main.ncl`
declares data and `outputs`, per file what goes into it.

A kind owns a file name, names the facts it reads (`facts = 'cargo_workspace`, read by gens),
and places what a package writes there with `place`, a function of those facts and one value
from `outputs`. gens applies it to each value on its own, so every unit keeps its lineage: the
expression the value was written as (`rust.lints`) and the path inside it.

A project's `gens.ncl` merges packages and customizes them: a plain field extends a value,
`| force` overrides one, and overriding without `force` fails naming both values.

```nickel
let loqui = import loqui in
{ registries.loqui.git = "https://github.com/srnnkls/loqui" }
& loqui.rust
& {
  kinds.cargo.lints = 'package,
  rust.lints.clippy.todo | force = "warn",
  rust.lints.clippy.print_stdout = "deny",
}
```

Fixed data stays a plain file, imported as it is (`lints = import "lints.toml"`); a project
merges into it like into any record.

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
