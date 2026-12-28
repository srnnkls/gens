let gens = import gens in { own.outputs."deny.toml".bans.deny | gens.Keyed "crate" = import "tables.toml" }
