let gens = import gens in
{ own.outputs."lint.toml" = { select = gens.freeze ["E", "F", "SIM"] } }
