let gens = import gens in
{ strict = gens.defaults { data = { name | gens.Seed = "x" } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
