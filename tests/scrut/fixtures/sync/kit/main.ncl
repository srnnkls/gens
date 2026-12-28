{
  kit = {
    kit = { size | default = 1, note | default = "hi\n" },
    kit.outputs = { "a.toml" = { x = kit.size }, "out/b.txt" = kit.note },
  },
}
