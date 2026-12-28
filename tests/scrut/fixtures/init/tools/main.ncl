{
  format = {
    rustfmt = {
      width | default = 90,
      outputs = { "rustfmt.toml" = { max_width = rustfmt.width } },
    },
  },
  taplo = {
    taplo = {
      indent | default = "  ",
      outputs = { "taplo.toml" = { formatting = { indent_string = taplo.indent } } },
    },
  },
}
