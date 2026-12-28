let gens = import gens in {
  own.outputs."a.toml".list | gens.Keyed "id" = {
    a.of | gens.Keyed "id" = { x = {} },
    b.deep.of | gens.Keyed "id" = { x = {} },
  },
}
