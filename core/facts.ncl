# What packages read about the project, `gens.facts`: per ecosystem, the values its manifests
# hold, named as the manifest spells them; a fact the project gives no ground for fails when read,
# saying where it comes from. A registry defines its own facts the same way, over `gens.files`.
let files = import files in
let glob = import glob in
let paths = import paths in
{
  # `go.mod`'s module path.
  go.module =
    let found =
      std.string.find "(?m)^module\\s+\"?([^\"\\s]+)" (std.record.get_or "go.mod" "" files)
    in
    if std.array.length found.groups == 0 then
      std.fail_with "go.module: the project has no go.mod declaring a module; set go.module in gens.ncl"
    else
      std.array.first found.groups,

  # The Cargo layout: `workspace`, whether the root manifest declares one; `members`, the
  # manifests of its packages; and `binaries`, the manifests of the members building a binary.
  cargo =
    (import "facts/cargo.ncl")
      glob."**/Cargo.toml"
      (paths."**/src/main.rs" & paths."**/src/bin/*.rs" & paths."**/src/bin/*/main.rs"),
}
