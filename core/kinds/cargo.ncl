# Cargo manifests. An output writes `Cargo.toml` as for a single crate; in a workspace, Cargo's
# inheritance spreads it: `[lints]` and `[package]` move into the root's `[workspace]` and every
# member inherits them, the rest stays in the root. `[workspace]` keys apply to a workspace only.
let gens = import "../main.ncl" in
let manifest = "Cargo.toml" in
let without = fun names table => std.record.filter (fun name _value => !(std.array.elem name names)) table in
{
  file = manifest,
  facts = 'cargo_workspace,

  # Where a workspace's members take their lints from: `[workspace.lints]`, or a table of their own.
  lints | [| 'workspace, 'package |] | default = 'workspace,

  place = fun layout written =>
    if !layout.workspace then
      { "%{manifest}" = without ["workspace"] written }
    else
      let shared =
        (if std.record.has_field "lints" written && lints == 'workspace then { lints = written.lints } else {})
        & (if std.record.has_field "package" written then { package = written.package } else {})
      in
      let member = fun path =>
        (
          if !(std.record.has_field "lints" written) then
            {}
          else if lints == 'package then
            { lints = written.lints }
          else if std.array.elem path layout.own_lints then
            {
              lints.workspace =
                gens.refuse
                  "the member sets lints of its own, which Cargo refuses beside inherited ones; move them to gens.ncl or use #[expect]"
                  true
            }
          else
            { lints.workspace = true }
        )
        & (
          if std.record.has_field "package" written then
            { package = std.record.map (fun _field _value => gens.freeze { workspace = true }) written.package }
          else
            {}
        )
      in
      let root = without ["lints", "package"] written in
      let root = if shared == {} then root else root & { workspace = shared } in
      std.array.fold_left
        (fun placed path => if member path == {} then placed else placed & { "%{path}" = member path })
        (if root == {} then {} else { "%{manifest}" = root })
        layout.members,
}
