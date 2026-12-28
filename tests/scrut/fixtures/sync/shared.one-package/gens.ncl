let gens = import gens in
{
  a.outputs."deny.toml".bans.deny | gens.Keyed "crate" = import "tables.toml",
}
