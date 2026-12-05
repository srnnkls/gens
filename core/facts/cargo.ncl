# A Cargo project's layout from its manifests and its binaries' sources, by path: whether the root
# manifest declares a workspace, the manifests of its members, and those of the members building a
# binary. Members follow Cargo: the root package, the directories `members` globs match unless
# `exclude` holds them (a member named literally wins), and the path dependencies of members inside
# the workspace, transitively. A member builds a binary through `[[bin]]`, or, unless `autobins` is
# false, through `src/main.rs` or a file under `src/bin`. Only members' manifests are parsed.
fun manifests sources =>
  let escape = fun text =>
    text
    |> std.string.characters
    |> std.array.map (fun char =>
      if std.array.elem char [".", "+", "(", ")", "{", "}", "^", "$", "|", "\\"] then "\\%{char}" else char
    )
    |> std.string.join ""
  in
  # A `members` glob, in the `glob` crate's syntax, as an anchored regex over a directory.
  let pattern = fun glob =>
    let regex =
      escape glob
      |> std.string.replace "**/" "\u{1}"
      |> std.string.replace "/**" "\u{2}"
      |> std.string.replace "*" "[^/]*"
      |> std.string.replace "?" "[^/]"
      |> std.string.replace "[!" "[^"
      |> std.string.replace "\u{1}" "(?:.*/)?"
      |> std.string.replace "\u{2}" "(?:/.*)?"
    in
    "^%{regex}$"
  in
  # A relative path with `.` and `..` resolved; a `..` above the root stays.
  let normal = fun path =>
    std.string.split "/" path
    |> std.array.fold_left
      (fun kept part =>
        if part == "" || part == "." then
          kept
        else if part == ".." && kept != [] && std.array.last kept != ".." then
          std.array.slice 0 (std.array.length kept - 1) kept
        else
          kept @ [part]
      )
      []
    |> std.string.join "/"
  in
  let dir = fun manifest => std.string.replace_regex "/?Cargo\\.toml$" "" manifest in
  # Whether a directory lies in another, by whole components, as Cargo's `Path::starts_with`.
  let under = fun prefix path => prefix == "" || path == prefix || std.string.is_match "^%{escape prefix}/" path in
  let parse = fun path => std.deserialize 'Toml manifests."%{path}" in
  let root = if std.record.has_field "Cargo.toml" manifests then parse "Cargo.toml" else {} in
  let package = if std.record.has_field "package" root then ["Cargo.toml"] else [] in
  let found =
    if !(std.record.has_field "workspace" root) then
      package
    else
      let listed = fun key => std.array.map normal (std.record.get_or key [] root.workspace) in
      let globs = listed "members" in
      let patterns = std.array.map pattern globs in
      let literal = std.array.filter (fun glob => !(std.string.is_match "[*?\\[]" glob)) globs in
      let excluded = fun path =>
        std.array.any (fun prefix => under prefix path) (listed "exclude")
        && !(std.array.any (fun member => under member path) literal)
      in
      let matched =
        std.record.fields manifests
        |> std.array.filter (fun manifest =>
          let path = dir manifest in
          path != ""
          && std.array.any (fun regex => std.string.is_match regex path) patterns
          && !(excluded path)
        )
      in
      let dependencies = fun manifest =>
        let parsed = parse manifest in
        let base = dir manifest in
        let tables = ["dependencies", "dev-dependencies", "build-dependencies"] in
        let of = fun record => std.array.flat_map (fun table => std.record.values (std.record.get_or table {} record)) tables in
        of parsed @ std.array.flat_map of (std.record.values (std.record.get_or "target" {} parsed))
        |> std.array.filter (fun dependency => std.is_record dependency && std.record.has_field "path" dependency)
        |> std.array.map (fun dependency => normal (if base == "" then dependency.path else "%{base}/%{dependency.path}"))
        |> std.array.filter (fun path => !(std.string.is_match "(^|/)\\.\\.(/|$)" path) && !(excluded path))
        |> std.array.map (fun path => "%{path}/Cargo.toml")
        |> std.array.filter (fun manifest => std.record.has_field manifest manifests)
      in
      let set = std.array.fold_left (fun found manifest => found & { "%{manifest}" = null }) {} in
      let rec close = fun found todo =>
        if todo == [] then
          found
        else
          let next =
            std.array.flat_map dependencies todo
            |> std.array.filter (fun manifest => !(std.record.has_field manifest found))
            |> set
          in
          close (std.record.merge_all [found, next]) (std.record.fields next)
      in
      let start = package @ matched in
      std.record.fields (close (set start) start)
  in
  let builds = fun manifest =>
    let parsed = parse manifest in
    let base = dir manifest in
    let prefix = if base == "" then "" else "%{escape base}/" in
    std.record.get_or "bin" [] parsed != []
    || (
      std.record.get_or "autobins" true (std.record.get_or "package" {} parsed)
      && std.array.any
        (fun path => std.string.is_match "^%{prefix}src/(main\\.rs|bin/[^/]+\\.rs|bin/[^/]+/main\\.rs)$" path)
        (std.record.fields sources)
    )
  in
  {
    workspace = std.record.has_field "workspace" root,
    members = found,
    binaries = std.array.filter builds found,
  }
