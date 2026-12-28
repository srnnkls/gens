let loqui = import loqui in
{ registries.loqui.path = "../loqui" }
& loqui.git.hk
& loqui.python
& loqui.git.hk.hooks.pre-commit
