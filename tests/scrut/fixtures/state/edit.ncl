let rec edit = fun path change data =>
  if path == [] then change data
  else
    let field = std.array.first path in
    let inner = edit (std.array.drop_first path) change (std.record.get field data) in
    std.record.update field inner data
in
{
  at = edit,
  values = edit ["m.toml"],
  entries = edit ["m.toml", "record", "entries"],
  origins = edit ["m.toml", "origins"],
}
