let gens = import gens in
{
  lint = gens.defaults { select = ["E", "F"] } & {
    select | optional,
    outputs = { "lint.toml" = { select = gens.freeze lint.select } },
  },
}
