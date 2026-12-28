let gens = import gens in
{ strict = gens.defaults { data.name = "x" } & { outputs = { "strict.toml" = { name = "v%{strict.data.name}", tier | default = "free", size = 1 } } } }
