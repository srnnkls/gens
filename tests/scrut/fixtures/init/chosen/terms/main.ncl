let gens = import gens in
let Signed = { holder | String, year | String } in
{
  terms = {
    license
      | [| 'Mit Signed, 'MitOrApache2 Signed |]
      | gens.Init
      | default = 'MitOrApache2 { holder = gens.host.git.user, year = gens.host.date.year },
    notice | [| 'Short, 'Long |] | gens.Init | default = 'Short,
    outputs = {
      "LICENSE" | gens.Seed =
        terms.license
        |> match {
          'Mit signed => "MIT, %{signed.year} %{signed.holder}\n",
          'MitOrApache2 signed => "MIT OR Apache-2.0, %{signed.year} %{signed.holder}\n",
        },
    },
  },
}
