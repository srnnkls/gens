let gens = import gens in { own.outputs."deny.toml".bans.deny | gens.Keyed "crate" = { redb.reason = "one opener" } }
