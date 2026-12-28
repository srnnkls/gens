let gens = import gens in
{
  license = {
    holder | String | gens.Init | default = gens.host.git.user,
    year | String | gens.Init | default = gens.host.date.year,
    outputs = { "LICENSE" | gens.Seed = "Copyright %{license.year} %{license.holder}\n" },
  },
}
