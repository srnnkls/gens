# rustfmt configuration, in whichever of its file names the project already uses.
let files = import "nickelfs://gens/files.ncl" in
{
  place = fun config =>
    let name =
      if std.record.has_field ".rustfmt.toml" files && !(std.record.has_field "rustfmt.toml" files) then
        ".rustfmt.toml"
      else
        "rustfmt.toml"
    in
    { "%{name}" = config },
}
