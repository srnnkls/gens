{
  suite = {
    suite = { size | default = 1, note | default = "hi\n" },
    suite.outputs = { "a.toml" = { x = suite.size }, "in/c.txt" = suite.note },
  },
}
