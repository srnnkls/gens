let gens = import gens in
{ own.outputs."lint.toml" = { select | gens.Keyed "rule" = { E.level = "warn" } } }
