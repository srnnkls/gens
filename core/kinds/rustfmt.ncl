# rustfmt configuration, in whichever of its file names the project already uses.
{
  file = "rustfmt.toml",
  facts = 'root_files,

  place = fun present config =>
    let name = if std.array.elem ".rustfmt.toml" present && !(std.array.elem file present) then ".rustfmt.toml" else file in
    { "%{name}" = config },
}
