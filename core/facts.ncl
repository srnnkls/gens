# What packages read about the project, `gens.facts`: per ecosystem, the values its manifests
# hold, named as the manifest spells them. A registry defines its own facts the same way, over
# `gens.files`.
let files = import "nickelfs://gens/files.ncl" in
{
  # `go.mod`'s module path.
  go =
    if std.record.has_field "go.mod" files then
      let found = std.string.find "(?m)^module\\s+\"?([^\"\\s]+)" files."go.mod" in
      if std.array.length found.groups == 0 then {} else { module = std.array.first found.groups }
    else
      {},
}
