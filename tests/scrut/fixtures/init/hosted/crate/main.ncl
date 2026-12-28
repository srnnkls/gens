let gens = import gens in
{
  crate = {
    repository | String | gens.Init | default = gens.host.git.repository,
    outputs = { "repo.json" = { url = crate.repository } },
  },
}
