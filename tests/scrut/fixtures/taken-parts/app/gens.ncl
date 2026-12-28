let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& {
  hk = loqui.git.hk & { inputs.shell = "bash", gate = "loose" },
  merges = loqui.git.merges,
}
