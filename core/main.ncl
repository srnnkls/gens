# gens's core library, which every package imports as `import gens`: placing outputs into files,
# the kinds of file whose place depends on the project, and markers gens reads.
{
  # Places an output's files into the project. A file a kind owns goes through the kind's rules,
  # with the facts the kind reads; any other file is taken as the output names it.
  place = fun kinds facts files =>
    files
    |> std.record.to_array
    |> std.array.map (fun { field = path, value = data } =>
      let owners = std.array.filter (fun kind => kind.file == path) (std.record.values kinds) in
      if std.array.length owners == 0 then
        { "%{path}" = data }
      else
        let kind = std.array.first owners in
        kind.place facts."%{std.string.from_enum kind.facts}" data
    )
    |> std.array.fold_left (fun placed file => placed & file) {},

  # The kinds of file whose place depends on the project. Each owns a file name and places what an
  # output writes there by the facts it reads; a project sets a kind's options in `gens.ncl` under
  # `kinds`, as in `kinds.cargo.lints = 'package`.
  kinds = {
    cargo = import "kinds/cargo.ncl",
    rustfmt = import "kinds/rustfmt.ncl",
  },

  # Marks every value in a record `| default`, which a project overrides with a plain field: a
  # package declares data through it, as `lints = gens.defaults (import "lints.toml")`. Nickel
  # puts a priority on one field, never on the fields under it, so records stay plain and only
  # their values take the priority. The fields lose any other annotation, so a field marked
  # `gens.Seed` is declared `| default` outside it; gens refuses one inside.
  defaults = fun data =>
    data
    |> std.record.to_array
    |> std.array.fold_left
      (fun marked { field = name, value = held } =>
        marked
        & (
          if std.is_record held then
            { "%{name}" = defaults held }
          else
            { "%{name}" | default = held }
        )
      )
      {},

  # The project's files, as text, by their path in the project: `gens.files."go.mod"`. gens reads
  # the files a registry's Nickel names literally; one the project lacks is absent.
  files = import "nickelfs://gens/files.ncl",

  # What packages read about the project, parsed from its files, as `gens.facts.go.module`; a
  # fact the project gives no ground for is absent. A value from a fact is declared `| default`
  # beside `gens.defaults`, which would read the fact even where the project overrides it.
  facts = import "facts.ncl",

  # Owns a table or list exactly as written: nothing may be added, and a list keeps its order.
  freeze = fun value => 'Freeze value,

  # Declares a value but refuses to write it while the project holds something the file's tool
  # rejects beside it: the sync conflicts, saying why, until the project changes.
  refuse = fun why held => 'Refuse { reason = why, value = held },

  # Writes a field's value once when absent; the project owns it from then on. A marker gens
  # reads from the field, `channel | gens.Seed = "1.100.1"`: the value stays as written, and an
  # override of the field keeps the mark.
  Seed = std.contract.custom (fun _label value => 'Ok value),
}
