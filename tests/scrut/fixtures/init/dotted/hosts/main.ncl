let gens = import gens in
{
  hosts = {
    "example.com" | String | gens.Init | default = gens.host.date.year,
    outputs = { "hosts.json" = { since = hosts."example.com" } },
  },
}
