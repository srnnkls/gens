let loqui = import loqui in
{ registries.loqui.path = "../loqui", hk.inputs.shell = "bash" }
& loqui.git
