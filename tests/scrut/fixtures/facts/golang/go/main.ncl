let gens = import gens in
{
  go =
    gens.defaults { lint.timeout = "5m" }
    & {
      module | String | default = gens.facts.go.module,
      outputs = { "golangci.json" = { prefix = go.module, timeout = go.lint.timeout } },
    },
}
