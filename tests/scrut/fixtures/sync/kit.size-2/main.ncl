{
  kit = {
    kit = { size | default = 2, note | default = "hi\n" },
    kit.outputs = { "a.toml" = { x = kit.size }, "out/b.txt" = kit.note },
  },
}
