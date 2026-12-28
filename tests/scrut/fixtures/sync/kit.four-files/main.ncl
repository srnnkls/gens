{
  kit = {
    kit = { size | default = 3, note | default = "bye\n" },
    kit.outputs = {
      "a.toml" = { x = kit.size },
      "in/c.txt" = kit.note,
      "out/b.txt" = kit.note,
      "z.toml" = { x = kit.size },
    },
  },
}
