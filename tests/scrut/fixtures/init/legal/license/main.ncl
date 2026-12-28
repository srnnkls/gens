let gens = import gens in
{
  license = {
    id | std.contract.Sequence [std.enum.TagOrString, [| 'MIT, 'Apache2 |]],
    holder | String,
    outputs =
      license.id
      |> match {
        'MIT => { "LICENSE" | gens.Seed = "MIT License, %{license.holder}\n" },
        'Apache2 => { "LICENSE" | gens.Seed = "Apache License 2.0, %{license.holder}\n" },
      },
  },
}
