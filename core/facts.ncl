# What packages read about the project, `gens.facts`: per ecosystem, the values its manifests
# hold, named as the manifest spells them; a fact the project gives no ground for fails when read,
# saying where it comes from. A registry defines its own facts the same way, over `gens.files`.
let files = import "nickelfs://gens/files.ncl" in
let glob = import "nickelfs://gens/glob.ncl" in
let host = import "nickelfs://gens/host.ncl" in
# Served only to registries reading a fact by name, so gens can check what it reaches.
let host =
  if std.record.has_field "git" host then
    host
  else
    std.fail_with "gens.facts.git and gens.facts.date are read by name only, as `gens.facts.git.user`"
in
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
      (glob."**/src/main.rs" & glob."**/src/bin/*.rs" & glob."**/src/bin/*/main.rs"),

  # What git and the clock give: they change by machine and by day, so only a file written once,
  # under `gens.Seed`, may hold them. `git.user` is git's `user.name`; `date.year` the year, in UTC.
  git.user =
    std.record.get_or
      "user"
      (std.fail_with "git.user: git has no user.name; set the value in gens.ncl")
      host.git,
  date.year = host.date.year,
}
