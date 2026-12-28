let gens = import gens in
{ ci = { outputs = { "ci.yml" | gens.Seed = "name: ci\non: push\n" } } }
