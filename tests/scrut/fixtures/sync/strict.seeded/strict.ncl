let gens = import gens in
{ strict = { data.name | gens.Seed | default = "x" } & { outputs = { "strict.toml" = { name = strict.data.name } } } }
