let gens = import gens in
{ strict = gens.defaults { data = { name = "x", size = 1 } } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
