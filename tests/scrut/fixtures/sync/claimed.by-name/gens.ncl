let gens = import gens in {
  a.outputs."a.toml".list | gens.Keyed "id" = { x.on = true },
  b.outputs."a.toml".list | gens.Keyed "name" = { y.on = true },
}
