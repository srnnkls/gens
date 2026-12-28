let gens = import gens in
{ ruff = gens.defaults { line-length = 100 } & { outputs."ruff.json" = { line-length = ruff.line-length } } }
