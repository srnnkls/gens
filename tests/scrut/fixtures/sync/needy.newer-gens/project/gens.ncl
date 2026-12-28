let needy = import needy in
{ gens = "0.2", registries.needy.path = "../registry" }
& needy.ci
