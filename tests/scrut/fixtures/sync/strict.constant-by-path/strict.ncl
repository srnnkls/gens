let gens = import gens in
{
  strict.size | default = 1,
  strict.outputs."strict.toml" = { size = strict.size },
  strict.outputs."NOTES.md" | gens.Seed = "Notes.\n",
  strict.outputs."tier.toml".tier = "free",
}
