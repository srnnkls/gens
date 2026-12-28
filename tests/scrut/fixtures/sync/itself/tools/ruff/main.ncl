let gens = import gens in
{
  ruff =
    gens.defaults { line-length = 100, lint.outputs = ["E"] }
    & {
      target-version | default = "py%{ruff.inputs.python}",
      inputs.python | default = "313",
      outputs."ruff.toml" = ruff,
    },
}
