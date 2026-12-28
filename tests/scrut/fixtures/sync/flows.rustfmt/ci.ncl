{
  ci.width | default = 100,
  ci.flow | default = import "ci.yml" as 'Text,
  ci.outputs = { "ci.yml" = ci.flow, "rustfmt.toml" = { max_width = ci.width } },
}
