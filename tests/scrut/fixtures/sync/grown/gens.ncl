let gens = import gens in { own.outputs."deny.toml".bans.deny | gens.Keyed "crate" = { atty = {}, redb.reason = "one writer" } }
