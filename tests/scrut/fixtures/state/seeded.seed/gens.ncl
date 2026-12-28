let gens = import gens in { own.outputs."s.toml" = { a | gens.Seed = 1 } }
