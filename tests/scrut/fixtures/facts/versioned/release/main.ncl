let gens = import gens in
{
  release = {
    version | String | default = std.string.trim (std.record.get_or "VERSION" "0.0.0" gens.files),
    outputs = { "release.json" = { version = release.version } },
  },
}
