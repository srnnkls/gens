let hosted = import hosted in
{
  gens = "0.1",
  registries = {
    hosted = {
      path = "../hosted",
    },
  },
}
& hosted.crate
& {
  crate = {
  },
}
