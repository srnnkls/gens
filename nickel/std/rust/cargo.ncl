# Cargo manifests: the files a fragment takes as inputs, and the selections it places units in.
let constants = import "constants.ncl" in
let workspace_manifests = fun key root =>
  std.record.get_or "workspace" {} root
  |> std.record.get_or key []
  |> std.array.map (fun dir => "%{dir}/%{constants.manifest}")
in
{
  # The root manifest, then the member manifests its workspace lists.
  inputs = fun files =>
    [constants.manifest] @ workspace_manifests "members" (std.record.get_or constants.manifest {} files),

  is_workspace = fun files => std.record.has_field "workspace" files."%{constants.manifest}",

  # The manifests selected by name: `root`, and `members` as Cargo counts them, the root when it
  # is also a package and every listed crate that is not excluded. `files` may hold other
  # packages' inputs too; only manifests are members.
  select = fun files =>
    let root = files."%{constants.manifest}" in
    let excluded = workspace_manifests "exclude" root in
    let is_manifest = fun path => std.array.last (std.string.split "/" path) == constants.manifest in
    let is_member = fun path =>
      if path == constants.manifest then
        std.record.has_field "package" root
      else
        is_manifest path && !(std.array.elem path excluded)
    in
    {
      root = [constants.manifest],
      members = std.array.filter is_member (std.record.fields files),
    },
}
