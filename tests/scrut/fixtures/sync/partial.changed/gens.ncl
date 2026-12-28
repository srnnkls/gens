let studio = import studio in
{
  gens = "0.1",
  registries = {
    studio = {
      path = "../studio",
    },
  },
}
& studio.studio
& {
  studio = {
    note = "ciao\n",
    size = 8,
  },
}
