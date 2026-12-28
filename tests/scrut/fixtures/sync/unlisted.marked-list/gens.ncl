let gens = import gens in { own.outputs."a.toml".list | gens.Keyed "id" = [{ id = "a" }] }
