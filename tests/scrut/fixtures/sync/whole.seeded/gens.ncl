let gens = import gens in
{ seeded = { outputs = { "seed.toml" | gens.Seed = { a = 1 } } } }
