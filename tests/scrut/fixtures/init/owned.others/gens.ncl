let signed = import signed in
{
  gens = "0.1",
  registries = {
    signed = {
      path = "../signed",
    },
  },
}
& signed.license
& {
  license = {
    holder = "Ada Vos and others",
    year = "2026",
  },
}
