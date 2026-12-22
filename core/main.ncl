# gens's core library, which every package imports as `import gens`: placing outputs into files,
# the layouts of files whose place depends on the project, and markers gens reads.
{
  # Places an output's files into the project. A file with a layout goes through the layout's
  # rules; any other file is taken as the output names it.
  place = fun layouts files =>
    files
    |> std.record.to_array
    |> std.array.map (fun { field = path, value = data } =>
      if std.record.has_field path layouts then layouts."%{path}".place data else { "%{path}" = data }
    )
    |> std.array.fold_left (fun placed file => placed & file) {},

  # The layouts of files whose place depends on the project, by file. Each places what an output
  # writes there by `facts`; a project sets a layout's options in `gens.ncl` under `layouts`, as in
  # `layouts."Cargo.toml".lints = 'package`.
  layouts = {
    "Cargo.toml" = import "layouts/cargo.ncl",
    "rustfmt.toml" = import "layouts/rustfmt.ncl",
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
            { "%{name}" = if held == {} then held else defaults held }
          else
            { "%{name}" | default = held }
        )
      )
      {},

  # The project's files, as text, by their path in the project: `gens.files."go.mod"`. gens reads
  # the files a registry's Nickel names literally; one the project lacks is absent.
  files = import files,

  # The project's files a pattern matches, as text by path: `gens.glob."**/Cargo.toml"`. The
  # pattern is literal, and the walk skips what the project's ignore files ignore and nested
  # repositories other than the submodules `.gitmodules` declares.
  glob = import glob,

  # The paths of the project's files a pattern matches, each to an empty record:
  # `gens.paths."**/src/main.rs"`, filtered as `gens.glob` is but without reading the files.
  paths = import paths,

  # The oldest gens the project and every registry it uses allow, the newest `gens` among their
  # manifests, as written: `gens.min_version` is "0.2" for a project needing loqui's "0.2" alone.
  min_version = import min_version,

  # gens 0.3.0's name for min_version.
  needs = min_version,

  # What packages read about the project, parsed from its files, as `gens.facts.go.module`; a
  # fact the project gives no ground for is absent. A value from a fact is declared `| default`
  # beside `gens.defaults`, which would read the fact even where the project overrides it.
  facts = import "facts.ncl",

  # Owns a table or list exactly as written: nothing may be added, and a list keeps its order.
  freeze = fun value => 'Freeze value,

  # Declares a value but refuses to write it while the project holds something the file's tool
  # rejects beside it: the sync conflicts, saying why, until the project changes.
  refuse = fun why held => 'Refuse { reason = why, value = held },

  # Declares a value but refuses to write it while the table holding it holds a value gens did
  # not write, which the file's tool rejects beside it.
  alone = fun why held => 'Alone { reason = why, value = held },

  # Writes a field's value once when absent; the project owns it from then on. A file written
  # whole follows its seed until the project edits it. A marker gens reads from the field,
  # `channel | gens.Seed = "1.100.1"`: the value stays as written, and an override of the field
  # keeps the mark.
  Seed = std.contract.custom (fun _label value => 'Ok value),

  # Makes a record the list of its tables, each named by what it holds in `field`.
  Keyed = fun field =>
    std.contract.custom (fun _label value =>
      value
      |> match {
        'Keyed { by, .. } if by != field => 'Error { message = "the list is keyed by %{by} already" },
        'Keyed keyed => 'Ok ('Keyed keyed),
        'Freeze list => 'Ok ('Freeze list),
        record => 'Ok ('Keyed { by = field, tables = record }),
      }),

  # Marks a file written whole as executable, on the file's key in `outputs`:
  # `"bin/check" | gens.Executable = tools.check`. gens sets the execute bits wherever
  # the file is readable, and sets them again on a sync while the file is gens's.
  Executable = std.contract.custom (fun _label value => 'Ok value),

  # What `gens init` reads of the host, for values marked `Init` only: git's `user`, `email` and
  # `remote` (origin's URL), the `repository` it names as an https URL, and `date.today` and
  # `date.year`, in UTC.
  host = import "host.ncl",

  # Marks a value `gens init` fills when the project leaves it out, writing what its default
  # evaluates to into `gens.ncl`: `holder | String | gens.Init | default = gens.host.git.user`.
  # One also `| optional` that the host cannot fill stays absent from every output.
  Init = std.contract.custom (fun _label value => 'Ok value),
}
