# Language-independent building blocks for loqui fragments.
#
# A fragment owns the values it states and nothing more: each field of a record and each
# element of a list on its own, so the project may add its own next to them.
let rec mergeable = fun value =>
  if std.is_record value then
    std.record.map (fun _ field => mergeable field) value
  else if std.is_array value then
    std.array.map mergeable value
  else
    value
in
{
  # Rebuilds imported TOML, JSON or YAML as Nickel records, so a project can merge into it.
  # shortcut: nickel-lang 2.2.0 panics merging into imported nested tables (nickel#2653); drop once fixed.
  include mergeable,

  # Gives each selection's units to every file in it: `selections` names sets of files, `units`
  # says what the files of each selection hold. A file in several selections gets them all.
  place = fun selections units =>
    units
    |> std.record.to_array
    |> std.array.flat_map (fun { field = name, value = selected_units } =>
      std.array.map (fun path => { "%{path}" = selected_units }) selections."%{name}"
    )
    |> std.array.fold_left (fun placed file => placed & file) {},

  # The first of `names` that `files` holds, or the first name when none exists yet: for tools
  # that accept several file names, so a project's existing choice is kept.
  one_of = fun names files =>
    let present = std.array.filter (fun name => std.record.has_field name files) names in
    [if present == [] then std.array.first names else std.array.first present],

  # Owns a table or list exactly as written: nothing may be added, and a list keeps its order.
  freeze = fun value => 'Freeze value,

  # Writes a field's value once when absent; the project owns it from then on. A marker gens
  # reads from the field, `channel | core.Seed = "1.100.1"`: the value stays as written, and an
  # override of the field keeps the mark.
  Seed = std.contract.custom (fun _label value => 'Ok value),
}
