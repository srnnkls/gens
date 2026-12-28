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
    holder = "Ada Vos",
    year = "2026",
  },
}
& { license.outputs."AUTHORS" = (import gens).host.git.user }
