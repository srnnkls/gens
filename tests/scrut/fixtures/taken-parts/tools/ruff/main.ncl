let gens = import gens in
{ needed | String, ruff = gens.defaults { line-length = 100 } & { outputs = { "ruff.toml" = ruff } } }
