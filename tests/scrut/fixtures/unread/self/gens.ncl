let self = import self in
{
  name = "self",
  gens = "0.1",
  packages.fmt = "fmt",
  registries.self.path = ".",
  widths.narrow = 80,
}
& self.fmt
