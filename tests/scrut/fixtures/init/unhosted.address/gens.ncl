let unfilled = import unfilled in
{
  gens = "0.1",
  registries = {
    unfilled = {
      path = "../unfilled",
    },
  },
}
& unfilled.kit
& { kit.outputs."url.json".url = kit.package.repository }
