{
  kit = {
    kit = { size | default = 4, note | default = "ciao\n" },
    kit.outputs = {
      "a.toml" = { x = kit.size },
      "in/c.txt" = kit.note,
      "z.toml" = { x = kit.size },
    },
  },
}
