let gens = import gens in
{
  limits = {
    values | gens.Init | default = {
      least = -3,
      most = 18446744073709551615,
      more = 1e21,
      rates = [1.5, 1 / 3, 2.0, -0.0],
      "no one" = null,
      strict = true,
      around = [[], {}],
    },
    outputs."limits.json" = { strict = limits.values.strict },
  },
}
