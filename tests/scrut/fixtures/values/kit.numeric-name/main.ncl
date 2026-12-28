{
  kit = {
    format = {
      width | default = 9007199254740993,
      days | default = ["monday"],
      depth | default = 2,
      outputs = {
        "a.toml".width = format.width,
        "0.toml".days = format.days,
        "c.json".depth = format.depth,
      },
    },
  },
}
