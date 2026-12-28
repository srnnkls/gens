{
  format = {
    width | default = 100,
    edition | default = "2024",
    outputs."rustfmt.toml" = { max_width = format.width, edition = format.edition },
  },
}
