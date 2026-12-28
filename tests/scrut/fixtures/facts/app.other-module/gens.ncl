let golang = import golang in
{
  gens = "0.1",
  registries = {
    golang = {
      path = "../golang",
    },
  },
}
& golang.go
& { go.module = "example.com/other" }
