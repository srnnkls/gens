let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& { hooks = loqui.git.hk & { inputs.shell = "bash", gate = "loose" } }
