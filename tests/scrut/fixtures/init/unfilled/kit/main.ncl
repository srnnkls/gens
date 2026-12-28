let gens = import gens in
{
  kit = {
    package = {
      name | String | default = "kit",
      repository | String | optional | gens.Init | default = gens.host.git.repository,
    },
    outputs = { "kit.json" = { package = kit.package } },
  },
}
