let gens = import gens in { own.outputs."a.json".a = [gens.paths."docs/***", gens.glob."../*"] }
