# Nickel

`std/` holds the library registry packages import (`core.ncl` for any file, `rust/` for Cargo
projects). The packages themselves live in a registry (`../registry/loqui/`): its `gens.ncl`
names them, and each package's `gens.ncl` declares data, `inputs` and `values`.

A project's `gens.ncl` merges packages and customizes them: a plain field extends a value,
`| force` overrides one, and overriding without `force` fails naming both values.

```nickel
let loqui = import "loqui/gens.ncl" in
loqui.rust & {
  rust.options.lints = 'package,
  rust.lints.clippy.todo | force = "warn",
  rust.lints.clippy.print_stdout = "deny",
}
```

Fixed data stays a plain file, imported through `core.mergeable` so a project can merge into it.

## Naming

A Nickel record's fields see each other, so `let edition = "2024" in { edition = edition }`
refers to itself and fails. Names are chosen so that this cannot happen:

1. Names are used qualified: imported modules (`constants.manifest`, `cargo.select`) and a
   package's own data, which lives in the package's namespace (`rust.lints`), the same path a
   project overrides. A qualified name cannot be mistaken for a field. A std module exports a
   binding of its own name with `include` (`{ include mergeable }`).
2. Inside the namespace, fields may build on their siblings; outside, nothing is destructured.
3. Functions take verb or relation names (`place`, `select`, `freeze`), parameters take role
   nouns (`files`, `path`). Records with arbitrary keys are built through `std`, not by hand.
4. A declaration keeps the file level apart from paths inside the file: a selection or file
   path is its own field, `root = { workspace.lints = … }`, never folded into a dotted path
   like `root.workspace.lints`.
