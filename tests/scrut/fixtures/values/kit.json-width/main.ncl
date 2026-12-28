{
  kit = {
    format = {
      width | default = 100,
      days | default = ["monday"],
      depth | default = 2,
      outputs = {
        "a.json".width = format.width,
        "b.toml".days = format.days,
        "c.json".depth = format.depth,
      },
    },
  },
}
