let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& { merges = loqui.git.merges }
