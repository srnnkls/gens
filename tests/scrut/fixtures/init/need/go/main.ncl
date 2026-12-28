{
  go = {
    module | String | doc "The Go module path, as example.com/app",
    outputs = { "golangci.json" = { prefix = go.module } },
  },
}
