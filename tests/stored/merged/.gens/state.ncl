# Written by gens sync: what it wrote into each file, and where each value came from.
{
  "ci.yml" = {
    registries = {
      ci = {
        registry = "flows",
      },
    },
    text = {
      hash = "d3698f94192b8ff5dd69c3e43db4908581f96e42c7ca1c0f361e8f8ab426f826",
      merged = [
        "name: checks",
        "on: [push, pull_request]",
        "jobs:",
        "  test:",
        "    runs-on: windows",
        "",
      ],
      origin = "ci/ci.flow",
      source = 'registry,
    },
  },
  "rustfmt.toml" = {
    record = {
      scheme = 'meros-1,
      entries = {
        max_width = { owned = "69f59c273b6e669ac32a6dd5e1b2cb63333d8b004f9696447aee2d422ce63763" },
      },
    },
    origins = {
      max_width = "ci/ci.width",
    },
    registries = {
      ci = {
        registry = "flows",
      },
    },
    sources = {
      max_width = 'project,
    },
    adopted = [
      "max_width",
    ],
    created = true,
  },
}
