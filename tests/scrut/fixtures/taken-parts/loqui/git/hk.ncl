let gens = import gens in
{
  inputs.shell | String,
  mise = gens.defaults { tools.hk = "2.14.0", hooks.postinstall = "hk install" },
  gate | default = "strict",
  steps = gens.defaults { fmt.check = "mise fmt --check" },
  outputs =
    let checks = std.record.values steps in
    {
      "mise.toml" = mise,
      "hk.json" = { include gate, shell = inputs.shell, steps = gens.freeze checks },
      "hk.pkl" = "%{gate}: %{std.serialize 'Json checks}\n",
    },
}
