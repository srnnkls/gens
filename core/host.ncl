let raw = import "nickelfs://gens/host.ncl" in
raw
& {
  git.repository =
    let trimmed = std.string.replace_regex "(\\.git)?/?$" "" raw.git.remote in
    if std.string.is_match "^https?://" trimmed then
      trimmed
    else
      let found = std.string.find "^(?:[a-z+]+://)?(?:[^@/]+@)?([^:/]+)[:/](.+)$" trimmed in
      if found.matched == "" then
        std.fail_with "git's remote.origin.url `%{raw.git.remote}` names no host and path"
      else
        "https://%{std.array.at 0 found.groups}/%{std.array.at 1 found.groups}",
}
