let gens = import gens in { own.outputs."tool.toml".rules | gens.Keyed "id" = { one.level = "warn" } }
