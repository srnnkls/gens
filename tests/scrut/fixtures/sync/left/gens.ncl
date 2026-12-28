let gens = import gens in
{
  b.outputs."deny.toml".bans.deny | gens.Keyed "crate" = import "store.yaml",
}
