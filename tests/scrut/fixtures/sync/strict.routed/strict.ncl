{
  strict.size | default = 1,
  strict.tier | default = "free",
  strict.outputs."strict.toml" = { size = strict.size },
  strict.outputs."tier.toml".tier = strict.tier,
}
