{
  studio = {
    studio = { size | default = 1, name | default = "ada", note | default = "hi\n" },
    studio.outputs = {
      "a.toml" = { x = studio.size },
      "b.toml" = { y = std.string.uppercase studio.name },
      "n.txt" = studio.note,
      "z.toml" = { x = studio.size },
    },
  },
}
