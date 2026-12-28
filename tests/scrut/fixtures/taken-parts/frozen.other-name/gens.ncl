let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& { rules = loqui.git.merges }
