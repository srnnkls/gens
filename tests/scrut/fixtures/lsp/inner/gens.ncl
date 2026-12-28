let gens = import gens in { own.outputs."tool.yaml".rules | gens.Keyed "id" = { one.on | gens.Keyed "path" = { src.level = "warn" } } }
