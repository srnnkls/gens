let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& {
  merges = loqui.git.merges,
  own = { v = 1, outputs."own.json" = { v = own.v } },
}
